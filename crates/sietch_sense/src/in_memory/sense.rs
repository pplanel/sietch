use std::{
    collections::BTreeSet,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use futures::{
    future::{BoxFuture, FutureExt},
    stream::StreamExt,
};
use sietch_common::Clock;

use super::{
    InMemoryAudioSink, InMemoryAudioSource, InMemoryCameraCapture, InMemoryPermissions,
    InMemoryScreenCapture,
};
use crate::{
    traits::{
        AudioSink, AudioSource, CameraCapture, FrameStream, ScreenCapture, SensePermissions,
        SensoryActions,
    },
    types::{
        CameraRequest, CaptureId, Image, ListenRequest, PermissionStatus, ScreenRequest,
        SenseError, SenseSessionId, SenseTicket, Sensed, Sensor, SpeechRequest, StreamId,
        StreamRequest, Utterance,
    },
};

/// A Host's worth of fakes behind [`SensoryActions`]: it checks approval and permission, then
/// drives the scripted devices.
#[derive(Debug)]
pub struct InMemorySense {
    permissions: Arc<InMemoryPermissions>,
    clock: Arc<dyn Clock>,
    session: SenseSessionId,
    source: Option<Arc<InMemoryAudioSource>>,
    screen: Option<Arc<InMemoryScreenCapture>>,
    camera: Option<Arc<InMemoryCameraCapture>>,
    sink: Option<InMemoryAudioSink>,
    denied_approvals: BTreeSet<Sensor>,
    next_capture: AtomicU64,
}

impl InMemorySense {
    /// A sense with no devices.
    #[must_use]
    pub fn new(
        permissions: Arc<InMemoryPermissions>,
        clock: Arc<dyn Clock>,
        session: SenseSessionId,
    ) -> Self {
        Self {
            permissions,
            clock,
            session,
            source: None,
            screen: None,
            camera: None,
            sink: None,
            denied_approvals: BTreeSet::new(),
            next_capture: AtomicU64::new(1),
        }
    }

    /// With a microphone.
    #[must_use]
    pub fn with_source(mut self, source: Arc<InMemoryAudioSource>) -> Self {
        self.source = Some(source);
        self
    }

    /// With a screen.
    #[must_use]
    pub fn with_screen(mut self, screen: Arc<InMemoryScreenCapture>) -> Self {
        self.screen = Some(screen);
        self
    }

    /// With a camera.
    #[must_use]
    pub fn with_camera(mut self, camera: Arc<InMemoryCameraCapture>) -> Self {
        self.camera = Some(camera);
        self
    }

    /// With a speaker.
    #[must_use]
    pub fn with_sink(mut self, sink: InMemoryAudioSink) -> Self {
        self.sink = Some(sink);
        self
    }

    /// The principal refuses to approve `sensor`.
    #[must_use]
    pub fn deny_approval(mut self, sensor: Sensor) -> Self {
        self.denied_approvals.insert(sensor);
        self
    }

    fn gate(&self, sensor: Sensor) -> Result<(), SenseError> {
        if self.denied_approvals.contains(&sensor) {
            return Err(SenseError::ApprovalDenied(sensor));
        }
        match self.permissions.status(sensor) {
            PermissionStatus::Granted => Ok(()),
            PermissionStatus::NotDetermined => Err(SenseError::PermissionNotDetermined(sensor)),
            PermissionStatus::Denied | PermissionStatus::Restricted => {
                Err(SenseError::PermissionDenied(sensor))
            }
        }
    }

    fn ticket(&self, sensor: Sensor) -> Result<SenseTicket, SenseError> {
        let id = self.next_capture.fetch_add(1, Ordering::Relaxed);
        Ok(SenseTicket {
            capture_id: CaptureId::new(id)?,
            sensor,
            at: self.clock.now(),
            session: self.session,
        })
    }

    fn stream_request(sample_rate: crate::types::SampleRate) -> Result<StreamRequest, SenseError> {
        Ok(StreamRequest {
            stream_id: StreamId::new(1)?,
            sample_rate,
        })
    }

    async fn listen_now(&self, request: ListenRequest) -> Result<Sensed<Utterance>, SenseError> {
        self.gate(Sensor::Microphone)?;
        let source = self
            .source
            .as_ref()
            .ok_or(SenseError::NoSenseSource(Sensor::Microphone))?;
        source
            .start(Self::stream_request(request.sample_rate)?)
            .await?;
        let mut samples: Vec<f32> = Vec::new();
        let mut first_pts = None;
        let result = loop {
            let wanted = request.max_samples.get();
            if u64::try_from(samples.len()).unwrap_or(u64::MAX) >= wanted {
                break Ok(());
            }
            match source.next_frame().await {
                Ok(Some(frame)) => {
                    first_pts.get_or_insert_with(|| frame.pts_samples());
                    samples.extend_from_slice(frame.samples());
                }
                Ok(None) => break Ok(()),
                Err(error) => break Err(error),
            }
        };
        source.stop().await?;
        result?;
        if samples.is_empty() {
            return Err(SenseError::Timeout(Sensor::Microphone));
        }
        let utterance = Utterance::new(samples, request.sample_rate, first_pts.unwrap_or(0))?;
        Ok(Sensed {
            descriptor: utterance.descriptor(),
            value: utterance,
            ticket: self.ticket(Sensor::Microphone)?,
        })
    }

    async fn hear_now(&self, request: StreamRequest) -> Result<FrameStream, SenseError> {
        self.gate(Sensor::Microphone)?;
        let source = Arc::clone(
            self.source
                .as_ref()
                .ok_or(SenseError::NoSenseSource(Sensor::Microphone))?,
        );
        source.start(request).await?;
        Ok(futures::stream::unfold(Some(source), |state| async move {
            let source = state?;
            match source.next_frame().await {
                Ok(Some(frame)) => Some((Ok(frame), Some(source))),
                Ok(None) => None,
                Err(error) => Some((Err(error), None)),
            }
        })
        .boxed())
    }

    async fn snapshot_now(
        &self,
        sensor: Sensor,
        camera_request: CameraRequest,
        screen_request: ScreenRequest,
    ) -> Result<Sensed<Image>, SenseError> {
        self.gate(sensor)?;
        let image = if sensor == Sensor::Screen {
            let screen = self
                .screen
                .as_ref()
                .ok_or(SenseError::NoSenseSource(sensor))?;
            screen.capture(screen_request).await?
        } else {
            let camera = self
                .camera
                .as_ref()
                .ok_or(SenseError::NoSenseSource(sensor))?;
            camera.capture(camera_request).await?
        };
        Ok(Sensed {
            descriptor: image.descriptor(),
            value: image,
            ticket: self.ticket(sensor)?,
        })
    }

    fn speech_now(&self) -> Result<Box<dyn AudioSink>, SenseError> {
        self.gate(Sensor::Speaker)?;
        let sink = self
            .sink
            .as_ref()
            .ok_or(SenseError::NoSenseSource(Sensor::Speaker))?;
        Ok(Box::new(sink.clone()))
    }
}

impl SensoryActions for InMemorySense {
    fn listen(
        &self,
        request: ListenRequest,
    ) -> BoxFuture<'_, Result<Sensed<Utterance>, SenseError>> {
        self.listen_now(request).boxed()
    }

    fn hear_stream(
        &self,
        request: StreamRequest,
    ) -> BoxFuture<'_, Result<FrameStream, SenseError>> {
        self.hear_now(request).boxed()
    }

    fn screen_snapshot(
        &self,
        request: ScreenRequest,
    ) -> BoxFuture<'_, Result<Sensed<Image>, SenseError>> {
        self.snapshot_now(Sensor::Screen, CameraRequest::default(), request)
            .boxed()
    }

    fn camera_snapshot(
        &self,
        request: CameraRequest,
    ) -> BoxFuture<'_, Result<Sensed<Image>, SenseError>> {
        self.snapshot_now(Sensor::Camera, request, ScreenRequest::default())
            .boxed()
    }

    fn open_speech(
        &self,
        _request: SpeechRequest,
    ) -> BoxFuture<'_, Result<Box<dyn AudioSink>, SenseError>> {
        async move { self.speech_now() }.boxed()
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU64;

    use bytes::Bytes;
    use futures::executor::block_on;
    use sietch_common::{FixedClock, MediaDescriptor, Timestamp};

    use super::*;
    use crate::types::{ImageFormat, SampleRate};

    fn rate() -> SampleRate {
        SampleRate::new(24_000).unwrap()
    }

    fn session() -> SenseSessionId {
        SenseSessionId::new(5).unwrap()
    }

    fn clock() -> Arc<dyn Clock> {
        Arc::new(FixedClock::at(Timestamp::from_unix_millis(1_000)))
    }

    fn granted() -> Arc<InMemoryPermissions> {
        Arc::new(InMemoryPermissions::granted_all())
    }

    fn sense(permissions: Arc<InMemoryPermissions>) -> InMemorySense {
        InMemorySense::new(permissions, clock(), session())
    }

    fn image() -> Image {
        Image::new(8, 4, ImageFormat::Png, Bytes::from_static(b"png")).unwrap()
    }

    fn listen_request(max: u64) -> ListenRequest {
        ListenRequest {
            sample_rate: rate(),
            max_samples: NonZeroU64::new(max).unwrap(),
        }
    }

    fn source(script: Vec<Result<Vec<f32>, SenseError>>) -> Arc<InMemoryAudioSource> {
        Arc::new(InMemoryAudioSource::new(script, 1_024).unwrap())
    }

    #[test]
    fn listen_gathers_an_utterance_with_descriptor_and_ticket() {
        let s = sense(granted()).with_source(source(vec![Ok(vec![0.1; 100]), Ok(vec![0.2; 100])]));
        let sensed = block_on(s.listen(listen_request(10_000))).unwrap();
        assert_eq!(sensed.value.samples().len(), 200);
        assert_eq!(sensed.descriptor, MediaDescriptor::audio(200, 24_000));
        assert_eq!(sensed.ticket.sensor, Sensor::Microphone);
        assert_eq!(sensed.ticket.at, Timestamp::from_unix_millis(1_000));
        assert_eq!(sensed.ticket.session, session());
        assert_eq!(sensed.ticket.capture_id.get(), 1);
    }

    #[test]
    fn listen_stops_at_max_samples() {
        let s = sense(granted()).with_source(source(vec![Ok(vec![0.1; 100]), Ok(vec![0.2; 100])]));
        let sensed = block_on(s.listen(listen_request(100))).unwrap();
        assert_eq!(sensed.value.samples().len(), 100);
    }

    #[test]
    fn listen_without_audio_times_out() {
        let s = sense(granted()).with_source(source(Vec::new()));
        assert_eq!(
            block_on(s.listen(listen_request(10))),
            Err(SenseError::Timeout(Sensor::Microphone))
        );
    }

    #[test]
    fn listen_reports_a_device_change() {
        let s = sense(granted()).with_source(source(vec![Err(SenseError::DeviceChanged(
            Sensor::Microphone,
        ))]));
        assert_eq!(
            block_on(s.listen(listen_request(10))),
            Err(SenseError::DeviceChanged(Sensor::Microphone))
        );
    }

    #[test]
    fn permission_and_approval_gates() {
        let permissions = Arc::new(InMemoryPermissions::new());
        let s = sense(Arc::clone(&permissions)).with_source(source(Vec::new()));
        assert_eq!(
            block_on(s.listen(listen_request(10))),
            Err(SenseError::PermissionNotDetermined(Sensor::Microphone))
        );
        permissions
            .set_status(Sensor::Microphone, PermissionStatus::Denied)
            .unwrap();
        assert_eq!(
            block_on(s.listen(listen_request(10))),
            Err(SenseError::PermissionDenied(Sensor::Microphone))
        );
        let denied = sense(granted()).deny_approval(Sensor::Screen);
        assert_eq!(
            block_on(denied.screen_snapshot(ScreenRequest::default())),
            Err(SenseError::ApprovalDenied(Sensor::Screen))
        );
    }

    #[test]
    fn missing_devices_are_no_sense_source() {
        let s = sense(granted());
        assert_eq!(
            block_on(s.listen(listen_request(10))),
            Err(SenseError::NoSenseSource(Sensor::Microphone))
        );
        assert!(matches!(
            block_on(s.hear_stream(StreamRequest {
                stream_id: StreamId::new(1).unwrap(),
                sample_rate: rate()
            })),
            Err(SenseError::NoSenseSource(Sensor::Microphone))
        ));
        assert_eq!(
            block_on(s.screen_snapshot(ScreenRequest::default())),
            Err(SenseError::NoSenseSource(Sensor::Screen))
        );
        assert_eq!(
            block_on(s.camera_snapshot(CameraRequest::default())),
            Err(SenseError::NoSenseSource(Sensor::Camera))
        );
        assert!(matches!(
            block_on(s.open_speech(SpeechRequest {
                stream_id: StreamId::new(1).unwrap(),
                sample_rate: rate()
            })),
            Err(SenseError::NoSenseSource(Sensor::Speaker))
        ));
    }

    #[test]
    fn hear_stream_yields_frames_then_the_error() {
        let s = sense(granted()).with_source(source(vec![
            Ok(vec![0.1; 4]),
            Err(SenseError::DeviceChanged(Sensor::Microphone)),
            Ok(vec![0.2; 4]),
        ]));
        let stream = block_on(s.hear_stream(StreamRequest {
            stream_id: StreamId::new(1).unwrap(),
            sample_rate: rate(),
        }))
        .unwrap();
        let items: Vec<_> = block_on(stream.collect());
        assert_eq!(items.len(), 2);
        assert!(items[0].is_ok());
        assert_eq!(items[1], Err(SenseError::DeviceChanged(Sensor::Microphone)));
    }

    #[test]
    fn snapshots_carry_descriptor_and_ticket() {
        let s = sense(granted())
            .with_screen(Arc::new(InMemoryScreenCapture::new(vec![Ok(image())])))
            .with_camera(Arc::new(InMemoryCameraCapture::new(vec![
                Ok(image()),
                Err(SenseError::Busy(Sensor::Camera)),
            ])));
        let shot = block_on(s.screen_snapshot(ScreenRequest::default())).unwrap();
        assert_eq!(shot.descriptor, MediaDescriptor::image(8, 4));
        assert_eq!(shot.ticket.sensor, Sensor::Screen);
        let photo = block_on(s.camera_snapshot(CameraRequest::default())).unwrap();
        assert_eq!(photo.ticket.sensor, Sensor::Camera);
        assert_eq!(photo.ticket.capture_id.get(), 2);
        assert_eq!(
            block_on(s.camera_snapshot(CameraRequest::default())),
            Err(SenseError::Busy(Sensor::Camera))
        );
    }

    #[test]
    fn open_speech_drives_the_sink_through_the_trait() {
        let sink = InMemoryAudioSink::new(64).unwrap();
        let s = sense(granted()).with_sink(sink.clone());
        let out = block_on(s.open_speech(SpeechRequest {
            stream_id: StreamId::new(1).unwrap(),
            sample_rate: rate(),
        }))
        .unwrap();
        block_on(out.write(crate::types::PcmFrame::new(vec![1.0, 2.0], rate(), 0))).unwrap();
        block_on(out.finish()).unwrap();
        assert_eq!(sink.play(2).unwrap(), vec![1.0, 2.0]);
        assert!(sink.is_finished().unwrap());
    }
}

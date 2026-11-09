use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

use futures::future::{BoxFuture, FutureExt};

use super::lock;
use crate::{
    ring::{RingConsumer, RingControl, RingCounters, RingProducer, audio_ring},
    traits::{AudioSink, AudioSource},
    types::{PcmFrame, SampleRate, SenseError, Sensor, StreamRequest},
};

/// One scripted step of a microphone: a block of samples, or an error.
pub type SourceStep = Result<Vec<f32>, SenseError>;

#[derive(Debug)]
struct SourceState {
    script: VecDeque<SourceStep>,
    producer: RingProducer,
    consumer: RingConsumer,
    rate: Option<SampleRate>,
    pts: u64,
}

/// A microphone that plays a script. Every block goes through the same ring write function
/// as a real device callback.
#[derive(Debug)]
pub struct InMemoryAudioSource {
    state: Mutex<SourceState>,
}

impl InMemoryAudioSource {
    /// A source that will yield `script`, through a ring of `ring_capacity` samples.
    ///
    /// # Errors
    /// [`SenseError::InvalidRequest`] when `ring_capacity` is zero.
    pub fn new(script: Vec<SourceStep>, ring_capacity: usize) -> Result<Self, SenseError> {
        let (producer, consumer, _control) = audio_ring(ring_capacity)?;
        Ok(Self {
            state: Mutex::new(SourceState {
                script: script.into(),
                producer,
                consumer,
                rate: None,
                pts: 0,
            }),
        })
    }

    fn start_now(&self, request: &StreamRequest) -> Result<(), SenseError> {
        let mut state = lock(&self.state)?;
        if state.rate.is_some() {
            return Err(SenseError::Busy(Sensor::Microphone));
        }
        state.rate = Some(request.sample_rate);
        Ok(())
    }

    fn next_now(&self) -> Result<Option<PcmFrame>, SenseError> {
        let mut state = lock(&self.state)?;
        let Some(rate) = state.rate else {
            return Err(SenseError::DeviceUnavailable(Sensor::Microphone));
        };
        let Some(step) = state.script.pop_front() else {
            return Ok(None);
        };
        let block = step?;
        if !state.producer.write(&block) {
            return Err(SenseError::Busy(Sensor::Microphone));
        }
        let mut samples = vec![0.0; block.len()];
        let read = state.consumer.read_available(&mut samples);
        samples.truncate(read);
        let pts = state.pts;
        state.pts += u64::try_from(read).unwrap_or(0);
        Ok(Some(PcmFrame::new(samples, rate, pts)))
    }

    fn stop_now(&self) -> Result<(), SenseError> {
        lock(&self.state)?.rate = None;
        Ok(())
    }
}

impl AudioSource for InMemoryAudioSource {
    fn start(&self, request: StreamRequest) -> BoxFuture<'_, Result<(), SenseError>> {
        async move { self.start_now(&request) }.boxed()
    }

    fn next_frame(&self) -> BoxFuture<'_, Result<Option<PcmFrame>, SenseError>> {
        async move { self.next_now() }.boxed()
    }

    fn stop(&self) -> BoxFuture<'_, Result<(), SenseError>> {
        async move { self.stop_now() }.boxed()
    }
}

#[derive(Debug)]
struct SinkState {
    producer: RingProducer,
    consumer: RingConsumer,
    control: RingControl,
    output: Vec<f32>,
    force_underrun: bool,
    finished: bool,
}

/// A speaker that records what it plays. Playback is driven by [`play`](Self::play), standing
/// in for the device callback.
#[derive(Debug, Clone)]
pub struct InMemoryAudioSink {
    state: Arc<Mutex<SinkState>>,
}

impl InMemoryAudioSink {
    /// A sink queueing up to `ring_capacity` samples.
    ///
    /// # Errors
    /// [`SenseError::InvalidRequest`] when `ring_capacity` is zero.
    pub fn new(ring_capacity: usize) -> Result<Self, SenseError> {
        let (producer, consumer, control) = audio_ring(ring_capacity)?;
        Ok(Self {
            state: Arc::new(Mutex::new(SinkState {
                producer,
                consumer,
                control,
                output: Vec::new(),
                force_underrun: false,
                finished: false,
            })),
        })
    }

    /// Plays `samples` samples: queued audio in order, completed with silence when the queue
    /// runs dry. Returns what came out.
    ///
    /// # Errors
    /// [`SenseError::Platform`] when the fake's lock is poisoned.
    pub fn play(&self, samples: usize) -> Result<Vec<f32>, SenseError> {
        let mut state = lock(&self.state)?;
        let mut out = vec![0.0; samples];
        if state.force_underrun {
            state.force_underrun = false;
            state.consumer.note_underrun();
        } else {
            state.consumer.read_or_silence(&mut out);
        }
        state.output.extend_from_slice(&out);
        Ok(out)
    }

    /// Makes the next [`play`](Self::play) an underrun: silence, without consuming the queue.
    ///
    /// # Errors
    /// [`SenseError::Platform`] when the fake's lock is poisoned.
    pub fn force_underrun(&self) -> Result<(), SenseError> {
        lock(&self.state)?.force_underrun = true;
        Ok(())
    }

    /// Everything played so far, silence included.
    ///
    /// # Errors
    /// [`SenseError::Platform`] when the fake's lock is poisoned.
    pub fn captured(&self) -> Result<Vec<f32>, SenseError> {
        Ok(lock(&self.state)?.output.clone())
    }

    /// The ring counters.
    ///
    /// # Errors
    /// [`SenseError::Platform`] when the fake's lock is poisoned.
    pub fn counters(&self) -> Result<RingCounters, SenseError> {
        Ok(lock(&self.state)?.control.counters())
    }

    /// Whether [`finish`](AudioSink::finish) was called.
    ///
    /// # Errors
    /// [`SenseError::Platform`] when the fake's lock is poisoned.
    pub fn is_finished(&self) -> Result<bool, SenseError> {
        Ok(lock(&self.state)?.finished)
    }

    fn write_now(&self, frame: &PcmFrame) -> Result<(), SenseError> {
        let mut state = lock(&self.state)?;
        if state.finished {
            return Err(SenseError::InvalidRequest("speech output already finished"));
        }
        if state.producer.write(frame.samples()) {
            Ok(())
        } else {
            Err(SenseError::Busy(Sensor::Speaker))
        }
    }

    fn flush_now(&self) -> Result<(), SenseError> {
        lock(&self.state)?.control.flush();
        Ok(())
    }

    fn finish_now(&self) -> Result<(), SenseError> {
        lock(&self.state)?.finished = true;
        Ok(())
    }
}

impl AudioSink for InMemoryAudioSink {
    fn write(&self, frame: PcmFrame) -> BoxFuture<'_, Result<(), SenseError>> {
        async move { self.write_now(&frame) }.boxed()
    }

    fn flush(&self) -> BoxFuture<'_, Result<(), SenseError>> {
        async move { self.flush_now() }.boxed()
    }

    fn finish(&self) -> BoxFuture<'_, Result<(), SenseError>> {
        async move { self.finish_now() }.boxed()
    }
}

#[cfg(test)]
mod tests {
    use futures::executor::block_on;

    use super::*;
    use crate::types::StreamId;

    fn rate() -> SampleRate {
        SampleRate::new(24_000).unwrap()
    }

    fn request() -> StreamRequest {
        StreamRequest {
            stream_id: StreamId::new(1).unwrap(),
            sample_rate: rate(),
        }
    }

    #[test]
    fn source_plays_its_script_with_contiguous_pts() {
        let source =
            InMemoryAudioSource::new(vec![Ok(vec![0.1; 4]), Ok(vec![0.2; 6])], 16).unwrap();
        block_on(source.start(request())).unwrap();
        let a = block_on(source.next_frame()).unwrap().unwrap();
        let b = block_on(source.next_frame()).unwrap().unwrap();
        assert_eq!((a.pts_samples(), a.len()), (0, 4));
        assert_eq!((b.pts_samples(), b.len()), (4, 6));
        assert_eq!(block_on(source.next_frame()), Ok(None));
        block_on(source.stop()).unwrap();
    }

    #[test]
    fn source_errors() {
        let source = InMemoryAudioSource::new(
            vec![
                Err(SenseError::DeviceChanged(Sensor::Microphone)),
                Ok(vec![0.0; 8]),
            ],
            4,
        )
        .unwrap();
        // Not started.
        assert_eq!(
            block_on(source.next_frame()),
            Err(SenseError::DeviceUnavailable(Sensor::Microphone))
        );
        block_on(source.start(request())).unwrap();
        // Started twice.
        assert_eq!(
            block_on(source.start(request())),
            Err(SenseError::Busy(Sensor::Microphone))
        );
        // Scripted error.
        assert_eq!(
            block_on(source.next_frame()),
            Err(SenseError::DeviceChanged(Sensor::Microphone))
        );
        // Block bigger than the ring overruns.
        assert_eq!(
            block_on(source.next_frame()),
            Err(SenseError::Busy(Sensor::Microphone))
        );
        assert!(InMemoryAudioSource::new(Vec::new(), 0).is_err());
    }

    #[test]
    fn sink_plays_in_order_and_flush_resumes() {
        let sink = InMemoryAudioSink::new(32).unwrap();
        block_on(sink.write(PcmFrame::new(vec![1.0, 2.0, 3.0], rate(), 0))).unwrap();
        assert_eq!(sink.play(1).unwrap(), vec![1.0]);
        block_on(sink.flush()).unwrap();
        block_on(sink.write(PcmFrame::new(vec![7.0, 8.0], rate(), 3))).unwrap();
        assert_eq!(sink.play(3).unwrap(), vec![7.0, 8.0, 0.0]);
        assert_eq!(sink.captured().unwrap(), vec![1.0, 7.0, 8.0, 0.0]);
        let counters = sink.counters().unwrap();
        assert_eq!((counters.flushes, counters.underruns), (1, 1));
    }

    #[test]
    fn sink_forced_underrun_keeps_the_queue() {
        let sink = InMemoryAudioSink::new(8).unwrap();
        block_on(sink.write(PcmFrame::new(vec![5.0, 6.0], rate(), 0))).unwrap();
        sink.force_underrun().unwrap();
        assert_eq!(sink.play(2).unwrap(), vec![0.0, 0.0]);
        assert_eq!(sink.counters().unwrap().underruns, 1);
        assert_eq!(sink.play(2).unwrap(), vec![5.0, 6.0]);
    }

    #[test]
    fn sink_full_and_finished_are_errors() {
        let sink = InMemoryAudioSink::new(2).unwrap();
        block_on(sink.write(PcmFrame::new(vec![0.0; 2], rate(), 0))).unwrap();
        assert_eq!(
            block_on(sink.write(PcmFrame::new(vec![0.0; 2], rate(), 2))),
            Err(SenseError::Busy(Sensor::Speaker))
        );
        assert_eq!(sink.counters().unwrap().overruns, 1);
        assert!(!sink.is_finished().unwrap());
        block_on(sink.finish()).unwrap();
        assert!(sink.is_finished().unwrap());
        assert!(matches!(
            block_on(sink.write(PcmFrame::new(vec![0.0], rate(), 4))),
            Err(SenseError::InvalidRequest(_))
        ));
    }
}

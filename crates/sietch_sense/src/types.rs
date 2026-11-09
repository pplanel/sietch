use std::{
    fmt,
    num::{NonZeroU32, NonZeroU64},
};

use bytes::Bytes;
use sietch_common::{MediaDescriptor, Timestamp};

use crate::wire::WireError;

/// Lowest accepted sample rate, in Hz.
pub const MIN_SAMPLE_RATE: u32 = 8_000;
/// Highest accepted sample rate, in Hz.
pub const MAX_SAMPLE_RATE: u32 = 192_000;

/// Everything that can go wrong when sensing.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SenseError {
    /// The operating system denied access to the sensor.
    #[error("permission denied for {0:?}")]
    PermissionDenied(Sensor),
    /// The user has not yet been asked about the sensor.
    #[error("permission not determined for {0:?}")]
    PermissionNotDetermined(Sensor),
    /// The principal's approval for the sensing was refused.
    #[error("approval denied for {0:?}")]
    ApprovalDenied(Sensor),
    /// The device is missing or cannot be opened.
    #[error("device unavailable for {0:?}")]
    DeviceUnavailable(Sensor),
    /// The device changed while in use.
    #[error("device changed for {0:?}")]
    DeviceChanged(Sensor),
    /// The device is in use by someone else.
    #[error("device busy for {0:?}")]
    Busy(Sensor),
    /// The sensor or the operation is not supported here.
    #[error("{0:?} is not supported")]
    Unsupported(Sensor),
    /// The operation did not finish in time.
    #[error("timed out sensing {0:?}")]
    Timeout(Sensor),
    /// The request is malformed.
    #[error("invalid request: {0}")]
    InvalidRequest(&'static str),
    /// No host offers the sensor.
    #[error("no sense source for {0:?}")]
    NoSenseSource(Sensor),
    /// The proxy that owns the hardware is not reachable.
    #[error("sense proxy unavailable")]
    ProxyUnavailable,
    /// The link to the host dropped.
    #[error("sense link lost")]
    LinkLost,
    /// The peer broke the wire protocol.
    #[error("sense protocol violation")]
    Protocol(#[from] WireError),
    /// The platform reported a failure of its own.
    #[error("platform failure: {0}")]
    Platform(String),
}

macro_rules! id_newtype {
    ($(#[$meta:meta])* $name:ident, $what:literal) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(NonZeroU64);

        impl $name {
            /// The id `value`.
            ///
            /// # Errors
            /// [`SenseError::InvalidRequest`] when `value` is zero.
            pub fn new(value: u64) -> Result<Self, SenseError> {
                NonZeroU64::new(value)
                    .map(Self)
                    .ok_or(SenseError::InvalidRequest(concat!($what, " must not be zero")))
            }

            /// The raw value.
            #[must_use]
            pub const fn get(self) -> u64 {
                self.0.get()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }
    };
}

id_newtype!(
    /// Identifies one audio stream between a gateway and a host.
    StreamId,
    "stream id"
);
id_newtype!(
    /// Identifies one capture (a snapshot or an utterance).
    CaptureId,
    "capture id"
);
id_newtype!(
    /// Identifies one sense session between a gateway and a host.
    SenseSessionId,
    "sense session id"
);
id_newtype!(
    /// The epoch of the lease that lets a gateway drive a host; a higher epoch supersedes.
    LeaseEpoch,
    "lease epoch"
);

/// Samples per second, bounded to [`MIN_SAMPLE_RATE`]..=[`MAX_SAMPLE_RATE`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SampleRate(NonZeroU32);

impl SampleRate {
    /// The rate `hz`.
    ///
    /// # Errors
    /// [`SenseError::InvalidRequest`] when `hz` is outside the accepted range.
    pub fn new(hz: u32) -> Result<Self, SenseError> {
        if !(MIN_SAMPLE_RATE..=MAX_SAMPLE_RATE).contains(&hz) {
            return Err(SenseError::InvalidRequest("sample rate out of range"));
        }
        NonZeroU32::new(hz)
            .map(Self)
            .ok_or(SenseError::InvalidRequest("sample rate out of range"))
    }

    /// The rate in Hz.
    #[must_use]
    pub const fn hz(self) -> u32 {
        self.0.get()
    }
}

/// The kinds of sensor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Sensor {
    /// Hearing.
    Microphone,
    /// Speaking.
    Speaker,
    /// Seeing the screen.
    Screen,
    /// Seeing through the camera.
    Camera,
}

/// Where the operating system stands on letting the sietch use a sensor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PermissionStatus {
    /// The user has not been asked.
    NotDetermined,
    /// The user refused.
    Denied,
    /// Policy forbids it.
    Restricted,
    /// Allowed.
    Granted,
}

/// The proof of one capture: what, by which sensor, when, in which session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SenseTicket {
    /// The capture it belongs to.
    pub capture_id: CaptureId,
    /// The sensor that produced it.
    pub sensor: Sensor,
    /// When, by the injected clock.
    pub at: Timestamp,
    /// The session it happened in.
    pub session: SenseSessionId,
}

/// A frame of mono audio. `pts_samples` is the index of its first sample in its stream.
#[derive(Clone, PartialEq)]
pub struct PcmFrame {
    samples: Vec<f32>,
    sample_rate: SampleRate,
    pts_samples: u64,
}

impl PcmFrame {
    /// A frame of `samples` starting at stream position `pts_samples`.
    #[must_use]
    pub const fn new(samples: Vec<f32>, sample_rate: SampleRate, pts_samples: u64) -> Self {
        Self {
            samples,
            sample_rate,
            pts_samples,
        }
    }

    /// The samples.
    #[must_use]
    pub fn samples(&self) -> &[f32] {
        &self.samples
    }

    /// Takes the samples out.
    #[must_use]
    pub fn into_samples(self) -> Vec<f32> {
        self.samples
    }

    /// The sample rate.
    #[must_use]
    pub const fn sample_rate(&self) -> SampleRate {
        self.sample_rate
    }

    /// The stream position of the first sample.
    #[must_use]
    pub const fn pts_samples(&self) -> u64 {
        self.pts_samples
    }

    /// The number of samples.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.samples.len()
    }

    /// Whether the frame has no samples.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }
}

impl fmt::Debug for PcmFrame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PcmFrame")
            .field("len", &self.samples.len())
            .field("sample_rate", &self.sample_rate)
            .field("pts_samples", &self.pts_samples)
            .finish_non_exhaustive()
    }
}

/// How an image's bytes are encoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImageFormat {
    /// PNG.
    Png,
    /// JPEG.
    Jpeg,
    /// Raw 8-bit RGBA.
    Rgba8,
}

/// A still image.
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    width: u32,
    height: u32,
    format: ImageFormat,
    data: Bytes,
}

impl Image {
    /// An image of `width` by `height` pixels in `data`.
    ///
    /// # Errors
    /// [`SenseError::InvalidRequest`] when a dimension is zero or `data` is empty.
    pub fn new(
        width: u32,
        height: u32,
        format: ImageFormat,
        data: Bytes,
    ) -> Result<Self, SenseError> {
        if width == 0 || height == 0 {
            return Err(SenseError::InvalidRequest(
                "image dimensions must not be zero",
            ));
        }
        if data.is_empty() {
            return Err(SenseError::InvalidRequest("image data must not be empty"));
        }
        Ok(Self {
            width,
            height,
            format,
            data,
        })
    }

    /// Width in pixels.
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Height in pixels.
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// The encoding.
    #[must_use]
    pub const fn format(&self) -> ImageFormat {
        self.format
    }

    /// The encoded bytes.
    #[must_use]
    pub const fn data(&self) -> &Bytes {
        &self.data
    }

    /// What this image is, without its bytes.
    #[must_use]
    pub const fn descriptor(&self) -> MediaDescriptor {
        MediaDescriptor::image(self.width, self.height)
    }
}

impl fmt::Debug for Image {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Image")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("format", &self.format)
            .field("len", &self.data.len())
            .finish_non_exhaustive()
    }
}

/// A stretch of speech heard, as mono audio.
#[derive(Clone, PartialEq)]
pub struct Utterance {
    samples: Vec<f32>,
    sample_rate: SampleRate,
    start_sample: u64,
}

impl Utterance {
    /// An utterance of `samples`, which began at stream position `start_sample`.
    ///
    /// # Errors
    /// [`SenseError::InvalidRequest`] when `samples` is empty.
    pub fn new(
        samples: Vec<f32>,
        sample_rate: SampleRate,
        start_sample: u64,
    ) -> Result<Self, SenseError> {
        if samples.is_empty() {
            return Err(SenseError::InvalidRequest("utterance must not be empty"));
        }
        Ok(Self {
            samples,
            sample_rate,
            start_sample,
        })
    }

    /// The samples.
    #[must_use]
    pub fn samples(&self) -> &[f32] {
        &self.samples
    }

    /// The sample rate.
    #[must_use]
    pub const fn sample_rate(&self) -> SampleRate {
        self.sample_rate
    }

    /// The stream position where it began.
    #[must_use]
    pub const fn start_sample(&self) -> u64 {
        self.start_sample
    }

    /// What this utterance is, without its samples: duration is samples over sample rate.
    #[must_use]
    pub fn descriptor(&self) -> MediaDescriptor {
        MediaDescriptor::audio(
            u64::try_from(self.samples.len()).unwrap_or(u64::MAX),
            self.sample_rate.hz(),
        )
    }
}

impl fmt::Debug for Utterance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Utterance")
            .field("len", &self.samples.len())
            .field("sample_rate", &self.sample_rate)
            .field("start_sample", &self.start_sample)
            .finish_non_exhaustive()
    }
}

/// A sensed value with its neutral description and its ticket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sensed<T> {
    /// The value.
    pub value: T,
    /// What it is, without its bytes.
    pub descriptor: MediaDescriptor,
    /// The proof of the capture.
    pub ticket: SenseTicket,
}

/// Asks to listen for one utterance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListenRequest {
    /// The rate to deliver.
    pub sample_rate: SampleRate,
    /// The most samples to gather.
    pub max_samples: NonZeroU64,
}

/// Asks for a continuous audio stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamRequest {
    /// The stream's id.
    pub stream_id: StreamId,
    /// The rate to deliver.
    pub sample_rate: SampleRate,
}

/// Asks for a screenshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ScreenRequest {
    /// Which display; `None` is the main one.
    pub display: Option<u32>,
}

/// Asks for a camera photo.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CameraRequest {
    /// Which camera, by name; `None` is the default one.
    pub device: Option<String>,
}

/// Asks to open a speech output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpeechRequest {
    /// The stream's id.
    pub stream_id: StreamId,
    /// The rate of the audio that will be written.
    pub sample_rate: SampleRate,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rate() -> SampleRate {
        SampleRate::new(24_000).unwrap()
    }

    #[test]
    fn sample_rate_rejects_out_of_range() {
        assert!(SampleRate::new(0).is_err());
        assert!(SampleRate::new(MIN_SAMPLE_RATE - 1).is_err());
        assert!(SampleRate::new(MAX_SAMPLE_RATE + 1).is_err());
        assert_eq!(SampleRate::new(48_000).unwrap().hz(), 48_000);
    }

    #[test]
    fn ids_reject_zero() {
        assert!(StreamId::new(0).is_err());
        assert!(CaptureId::new(0).is_err());
        assert!(SenseSessionId::new(0).is_err());
        assert!(LeaseEpoch::new(0).is_err());
        assert_eq!(LeaseEpoch::new(7).unwrap().get(), 7);
        assert_eq!(StreamId::new(3).unwrap().to_string(), "3");
    }

    #[test]
    fn utterance_descriptor_is_samples_over_rate() {
        let utterance = Utterance::new(vec![0.0; 12_000], rate(), 0).unwrap();
        assert_eq!(
            utterance.descriptor(),
            MediaDescriptor::audio(12_000, 24_000)
        );
        assert!(Utterance::new(Vec::new(), rate(), 0).is_err());
    }

    #[test]
    fn image_descriptor_is_its_dimensions() {
        let image = Image::new(640, 480, ImageFormat::Png, Bytes::from_static(b"png")).unwrap();
        assert_eq!(image.descriptor(), MediaDescriptor::image(640, 480));
        assert!(Image::new(0, 1, ImageFormat::Png, Bytes::from_static(b"x")).is_err());
        assert!(Image::new(1, 0, ImageFormat::Png, Bytes::from_static(b"x")).is_err());
        assert!(Image::new(1, 1, ImageFormat::Png, Bytes::new()).is_err());
    }

    #[test]
    fn debug_never_shows_samples_or_bytes() {
        let frame = PcmFrame::new(vec![0.123_456; 4], rate(), 9);
        let utterance = Utterance::new(vec![0.654_321; 4], rate(), 0).unwrap();
        let image = Image::new(2, 2, ImageFormat::Png, Bytes::from_static(b"SECRETBYTES")).unwrap();
        let text = format!("{frame:?} {utterance:?} {image:?}");
        assert!(!text.contains("0.123"));
        assert!(!text.contains("0.654"));
        assert!(!text.contains("SECRET"));
        assert!(!text.contains("83, 69"));
        assert!(text.contains("len"));
    }

    #[test]
    fn frame_accessors() {
        let frame = PcmFrame::new(vec![1.0, 2.0], rate(), 5);
        assert_eq!(frame.len(), 2);
        assert!(!frame.is_empty());
        assert_eq!(frame.pts_samples(), 5);
        assert_eq!(frame.sample_rate(), rate());
        assert_eq!(frame.samples(), &[1.0, 2.0]);
        assert_eq!(frame.into_samples(), vec![1.0, 2.0]);
    }
}

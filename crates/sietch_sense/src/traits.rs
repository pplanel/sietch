use std::fmt;

use futures::{future::BoxFuture, stream::BoxStream};

use crate::{
    types::{
        CameraRequest, Image, ListenRequest, PcmFrame, PermissionStatus, ScreenRequest, SenseError,
        Sensed, Sensor, SpeechRequest, StreamRequest, Utterance,
    },
    wire::WireMessage,
};

/// A stream of audio frames; an error is its last item.
pub type FrameStream = BoxStream<'static, Result<PcmFrame, SenseError>>;

/// What the Leader can do with its senses; one implementation talks to a remote host, another
/// to local hardware.
pub trait SensoryActions: Send + Sync + fmt::Debug {
    /// Listens for one utterance.
    fn listen(
        &self,
        request: ListenRequest,
    ) -> BoxFuture<'_, Result<Sensed<Utterance>, SenseError>>;

    /// Opens a continuous audio stream.
    fn hear_stream(&self, request: StreamRequest)
    -> BoxFuture<'_, Result<FrameStream, SenseError>>;

    /// Takes a screenshot.
    fn screen_snapshot(
        &self,
        request: ScreenRequest,
    ) -> BoxFuture<'_, Result<Sensed<Image>, SenseError>>;

    /// Takes a camera photo.
    fn camera_snapshot(
        &self,
        request: CameraRequest,
    ) -> BoxFuture<'_, Result<Sensed<Image>, SenseError>>;

    /// Opens a speech output.
    fn open_speech(
        &self,
        request: SpeechRequest,
    ) -> BoxFuture<'_, Result<Box<dyn AudioSink>, SenseError>>;
}

/// A microphone, on the Host side.
pub trait AudioSource: Send + Sync + fmt::Debug {
    /// Starts capturing.
    fn start(&self, request: StreamRequest) -> BoxFuture<'_, Result<(), SenseError>>;

    /// The next frame; `None` when the source has ended.
    fn next_frame(&self) -> BoxFuture<'_, Result<Option<PcmFrame>, SenseError>>;

    /// Stops capturing.
    fn stop(&self) -> BoxFuture<'_, Result<(), SenseError>>;
}

/// A speaker, on the Host side.
pub trait AudioSink: Send + Sync + fmt::Debug {
    /// Queues a frame for playback.
    fn write(&self, frame: PcmFrame) -> BoxFuture<'_, Result<(), SenseError>>;

    /// Discards what is queued.
    fn flush(&self) -> BoxFuture<'_, Result<(), SenseError>>;

    /// Ends the output after what is queued has played.
    fn finish(&self) -> BoxFuture<'_, Result<(), SenseError>>;
}

/// A display, on the Host side.
pub trait ScreenCapture: Send + Sync + fmt::Debug {
    /// Captures the screen.
    fn capture(&self, request: ScreenRequest) -> BoxFuture<'_, Result<Image, SenseError>>;
}

/// A camera, on the Host side.
pub trait CameraCapture: Send + Sync + fmt::Debug {
    /// Takes a photo.
    fn capture(&self, request: CameraRequest) -> BoxFuture<'_, Result<Image, SenseError>>;
}

/// The operating system's permissions for the sensors.
pub trait SensePermissions: Send + Sync + fmt::Debug {
    /// The current status; never prompts.
    fn status(&self, sensor: Sensor) -> PermissionStatus;

    /// Asks the user when the status is not determined; returns the resulting status.
    fn request(&self, sensor: Sensor) -> BoxFuture<'_, Result<PermissionStatus, SenseError>>;
}

/// Why a link operation failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LinkError {
    /// The other end is gone.
    #[error("link closed")]
    Closed,
}

impl From<LinkError> for SenseError {
    fn from(error: LinkError) -> Self {
        match error {
            LinkError::Closed => Self::LinkLost,
        }
    }
}

/// A duplex, ordered link between the gateway and a host.
pub trait SenseLink: Send + Sync + fmt::Debug {
    /// Sends a message.
    fn send(&self, message: WireMessage) -> BoxFuture<'_, Result<(), LinkError>>;

    /// Receives the next message, waiting for it.
    fn recv(&self) -> BoxFuture<'_, Result<WireMessage, LinkError>>;
}

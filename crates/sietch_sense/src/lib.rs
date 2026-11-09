//! The sensory domain of the sietch: neutral media types, the sensory traits, a lock-free audio
//! ring, an energy VAD, the Gateway/Host wire protocol and deterministic in-memory fakes.
//! Pure and platform-agnostic: hardware, gRPC mapping and metering live elsewhere.

pub mod in_memory;
pub mod ring;
pub mod traits;
pub mod types;
pub mod vad;
pub mod wire;

pub use in_memory::{
    InMemoryAudioSink, InMemoryAudioSource, InMemoryCameraCapture, InMemoryLink,
    InMemoryPermissions, InMemoryScreenCapture, InMemorySense, in_memory_link_pair,
};
pub use ring::{
    CapturePump, PumpFormat, PumpItem, PumpReport, RingConsumer, RingControl, RingCounters,
    RingProducer, audio_ring,
};
pub use traits::{
    AudioSink, AudioSource, CameraCapture, FrameStream, LinkError, ScreenCapture, SenseLink,
    SensePermissions, SensoryActions,
};
pub use types::{
    CameraRequest, CaptureId, Image, ImageFormat, LeaseEpoch, ListenRequest, PcmFrame,
    PermissionStatus, SampleRate, ScreenRequest, SenseError, SenseSessionId, SenseTicket, Sensed,
    Sensor, SpeechRequest, StreamId, StreamRequest, Utterance,
};
pub use vad::{EnergyVad, EnergyVadConfig, Vad, VadEvent};
pub use wire::{Limits, PROTO_VERSION, Payload, WireError, WireMessage, WireValidator};

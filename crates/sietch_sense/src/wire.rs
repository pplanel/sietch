use std::{collections::BTreeMap, fmt};

use bytes::Bytes;
use sietch_common::MediaDescriptor;

use crate::{
    types::{
        CaptureId, LeaseEpoch, PermissionStatus, SampleRate, SenseSessionId, Sensor, StreamId,
    },
    vad::VadEvent,
};

/// The protocol version this crate speaks.
pub const PROTO_VERSION: u32 = 1;

/// Why a wire message was rejected.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WireError {
    /// The peer speaks another protocol version.
    #[error("incompatible protocol version: peer {peer}, ours {ours}")]
    IncompatibleVersion {
        /// The peer's version.
        peer: u32,
        /// Ours.
        ours: u32,
    },
    /// An audio frame is bigger than the negotiated `max_frame_bytes`.
    #[error("frame of {len} bytes exceeds the limit of {max}")]
    FrameTooLarge {
        /// The payload size.
        len: usize,
        /// The negotiated limit.
        max: u32,
    },
    /// A media chunk is bigger than the negotiated chunk size.
    #[error("chunk of {len} bytes exceeds the limit of {max}")]
    ChunkTooLarge {
        /// The payload size.
        len: usize,
        /// The negotiated limit.
        max: u32,
    },
    /// A medium is bigger than the negotiated `max_media_bytes`.
    #[error("media of {size} bytes exceeds the limit of {max}")]
    MediaTooLarge {
        /// The declared size.
        size: u64,
        /// The negotiated limit.
        max: u64,
    },
    /// Sequence numbers on a channel did not strictly increase.
    #[error("non-monotonic seq on {channel:?}: got {got} after {last}")]
    NonMonotonicSeq {
        /// The channel.
        channel: Channel,
        /// The last seq accepted.
        last: u64,
        /// The offending seq.
        got: u64,
    },
    /// The bytes received for a medium do not add up to its declared size.
    #[error("media size mismatch: declared {declared}, received {received}")]
    SizeMismatch {
        /// The size in `MediaBegin`.
        declared: u64,
        /// The bytes actually received.
        received: u64,
    },
    /// A chunk arrived for a medium that was never begun, or out of order.
    #[error("unexpected media chunk")]
    UnexpectedChunk,
    /// A limit was zero.
    #[error("negotiated limits must be non-zero")]
    ZeroLimit,
}

/// The logical channels multiplexed on one link.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Channel {
    /// Handshake, heartbeat, permissions, detach.
    Control,
    /// Microphone audio and VAD.
    Audio,
    /// Snapshots.
    Media,
    /// Speech output.
    Speech,
}

/// Limits both sides agree on; all non-zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::struct_field_names)]
pub struct Limits {
    max_frame_bytes: u32,
    max_chunk_bytes: u32,
    max_media_bytes: u64,
}

impl Limits {
    /// Validated limits.
    ///
    /// # Errors
    /// [`WireError::ZeroLimit`] when any is zero.
    pub const fn new(
        max_frame_bytes: u32,
        max_chunk_bytes: u32,
        max_media_bytes: u64,
    ) -> Result<Self, WireError> {
        if max_frame_bytes == 0 || max_chunk_bytes == 0 || max_media_bytes == 0 {
            return Err(WireError::ZeroLimit);
        }
        Ok(Self {
            max_frame_bytes,
            max_chunk_bytes,
            max_media_bytes,
        })
    }

    /// Largest audio frame payload.
    #[must_use]
    pub const fn max_frame_bytes(&self) -> u32 {
        self.max_frame_bytes
    }

    /// Largest media or speech chunk payload.
    #[must_use]
    pub const fn max_chunk_bytes(&self) -> u32 {
        self.max_chunk_bytes
    }

    /// Largest whole medium.
    #[must_use]
    pub const fn max_media_bytes(&self) -> u64 {
        self.max_media_bytes
    }
}

/// A device change reported by the host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceEventKind {
    /// A device appeared.
    Added,
    /// A device went away.
    Removed,
    /// The default device changed.
    DefaultChanged,
}

/// Why a peer detaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetachReason {
    /// Orderly goodbye.
    Normal,
    /// A newer lease epoch took over.
    Superseded,
    /// The peer is shutting down.
    Shutdown,
}

/// Why a capture failed, as a code (no free text on the wire).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureErrorCode {
    /// Permission denied.
    PermissionDenied,
    /// Permission not determined.
    PermissionNotDetermined,
    /// Device unavailable.
    DeviceUnavailable,
    /// Device busy.
    Busy,
    /// Not supported.
    Unsupported,
    /// Anything else.
    Platform,
}

macro_rules! plain_debug_payload {
    ($name:ident { $($field:ident : $ty:ty),* $(,)? }) => {
        #[derive(Clone, PartialEq, Eq)]
        #[doc = concat!("The `", stringify!($name), "` message.")]
        pub struct $name {
            $(
                #[doc = concat!("The `", stringify!($field), "` field.")]
                pub $field: $ty,
            )*
            /// The payload.
            pub data: Bytes,
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_struct(stringify!($name))
                    $(.field(stringify!($field), &self.$field))*
                    .field("len", &self.data.len())
                    .finish_non_exhaustive()
            }
        }
    };
}

plain_debug_payload!(AudioFrame {
    stream: StreamId,
    sample_rate: SampleRate,
    pts_samples: u64
});
plain_debug_payload!(MediaChunk {
    capture: CaptureId,
    offset: u64,
    last: bool
});
plain_debug_payload!(SpeechChunk {
    stream: StreamId,
    pts_samples: u64
});

/// The first message of a host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hello {
    /// The host's protocol version.
    pub proto_version: u32,
    /// The sensors the host offers.
    pub sensors: Vec<Sensor>,
}

/// The gateway's answer to [`Hello`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Welcome {
    /// The gateway's protocol version.
    pub proto_version: u32,
    /// The session being opened.
    pub session: SenseSessionId,
    /// The lease epoch under which the host acts.
    pub epoch: LeaseEpoch,
    /// The negotiated limits.
    pub limits: Limits,
}

/// Announces a medium that follows in [`MediaChunk`]s. Hashing is the consumer's job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaBegin {
    /// The capture.
    pub capture: CaptureId,
    /// The sensor.
    pub sensor: Sensor,
    /// What the medium is.
    pub descriptor: MediaDescriptor,
    /// Total bytes to follow.
    pub size: u64,
    /// The SHA-256 of the whole medium, carried as data.
    pub sha256: [u8; 32],
}

/// The body of a wire message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Payload {
    /// Host introduces itself.
    Hello(Hello),
    /// Gateway accepts.
    Welcome(Welcome),
    /// Liveness.
    Heartbeat {
        /// Echoed by the peer.
        token: u64,
    },
    /// Start the microphone.
    StartMic {
        /// The stream to open.
        stream: StreamId,
        /// The rate to deliver.
        sample_rate: SampleRate,
    },
    /// Stop the microphone.
    StopMic {
        /// The stream to close.
        stream: StreamId,
    },
    /// Microphone audio.
    AudioFrame(AudioFrame),
    /// Voice activity.
    Vad {
        /// The stream.
        stream: StreamId,
        /// The event.
        event: VadEvent,
    },
    /// Ask for a snapshot.
    Capture {
        /// The capture.
        capture: CaptureId,
        /// The sensor, `Screen` or `Camera`.
        sensor: Sensor,
    },
    /// A snapshot begins.
    MediaBegin(MediaBegin),
    /// A piece of a snapshot.
    MediaChunk(MediaChunk),
    /// A capture failed.
    CaptureError {
        /// The capture.
        capture: CaptureId,
        /// Why.
        code: CaptureErrorCode,
    },
    /// Open a speech output.
    OpenSpeech {
        /// The stream.
        stream: StreamId,
        /// The rate of the audio.
        sample_rate: SampleRate,
    },
    /// Speech audio.
    SpeechChunk(SpeechChunk),
    /// Drop what is queued.
    SpeechFlush {
        /// The stream.
        stream: StreamId,
    },
    /// No more speech on this stream.
    SpeechFinish {
        /// The stream.
        stream: StreamId,
    },
    /// The host grants more samples of credit.
    SpeechCredit {
        /// The stream.
        stream: StreamId,
        /// Samples granted.
        samples: u64,
    },
    /// Playback counters.
    SpeechStats {
        /// The stream.
        stream: StreamId,
        /// Underruns so far.
        underruns: u64,
        /// Overruns so far.
        overruns: u64,
    },
    /// A permission changed.
    PermissionChanged {
        /// The sensor.
        sensor: Sensor,
        /// Its new status.
        status: PermissionStatus,
    },
    /// A device changed.
    DeviceEvent {
        /// The sensor.
        sensor: Sensor,
        /// What happened.
        kind: DeviceEventKind,
    },
    /// Leave.
    Detach {
        /// Why.
        reason: DetachReason,
    },
}

/// One message on the link: its channel, its sequence number and its body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireMessage {
    /// The channel.
    pub channel: Channel,
    /// Strictly increasing per channel.
    pub seq: u64,
    /// The body.
    pub payload: Payload,
}

/// Checks the messages of one direction of a link against the protocol and the limits.
#[derive(Debug)]
pub struct WireValidator {
    limits: Limits,
    last_seq: BTreeMap<Channel, u64>,
    media: BTreeMap<CaptureId, MediaProgress>,
}

#[derive(Debug, Clone, Copy)]
struct MediaProgress {
    declared: u64,
    received: u64,
}

impl WireValidator {
    /// A validator enforcing `limits`.
    #[must_use]
    pub const fn new(limits: Limits) -> Self {
        Self {
            limits,
            last_seq: BTreeMap::new(),
            media: BTreeMap::new(),
        }
    }

    /// Accepts or rejects `message`, updating the per-channel state when accepted.
    ///
    /// # Errors
    /// A [`WireError`] naming the first rule broken.
    pub fn check(&mut self, message: &WireMessage) -> Result<(), WireError> {
        if let Some(last) = self.last_seq.get(&message.channel).copied()
            && message.seq <= last
        {
            return Err(WireError::NonMonotonicSeq {
                channel: message.channel,
                last,
                got: message.seq,
            });
        }
        self.check_payload(&message.payload)?;
        self.last_seq.insert(message.channel, message.seq);
        Ok(())
    }

    fn check_payload(&mut self, payload: &Payload) -> Result<(), WireError> {
        match payload {
            Payload::Hello(Hello { proto_version, .. })
            | Payload::Welcome(Welcome { proto_version, .. })
                if *proto_version != PROTO_VERSION =>
            {
                Err(WireError::IncompatibleVersion {
                    peer: *proto_version,
                    ours: PROTO_VERSION,
                })
            }
            Payload::AudioFrame(AudioFrame { data, .. })
            | Payload::SpeechChunk(SpeechChunk { data, .. }) => self.check_frame(data.len()),
            Payload::MediaBegin(begin) => self.begin_media(begin),
            Payload::MediaChunk(chunk) => self.accept_chunk(chunk),
            _ => Ok(()),
        }
    }

    fn check_frame(&self, len: usize) -> Result<(), WireError> {
        if u64::try_from(len).unwrap_or(u64::MAX) > u64::from(self.limits.max_frame_bytes) {
            return Err(WireError::FrameTooLarge {
                len,
                max: self.limits.max_frame_bytes,
            });
        }
        Ok(())
    }

    fn begin_media(&mut self, begin: &MediaBegin) -> Result<(), WireError> {
        if begin.size > self.limits.max_media_bytes {
            return Err(WireError::MediaTooLarge {
                size: begin.size,
                max: self.limits.max_media_bytes,
            });
        }
        self.media.insert(
            begin.capture,
            MediaProgress {
                declared: begin.size,
                received: 0,
            },
        );
        Ok(())
    }

    fn accept_chunk(&mut self, chunk: &MediaChunk) -> Result<(), WireError> {
        let len = u64::try_from(chunk.data.len()).unwrap_or(u64::MAX);
        if len > u64::from(self.limits.max_chunk_bytes) {
            return Err(WireError::ChunkTooLarge {
                len: chunk.data.len(),
                max: self.limits.max_chunk_bytes,
            });
        }
        let progress = self
            .media
            .get_mut(&chunk.capture)
            .ok_or(WireError::UnexpectedChunk)?;
        if chunk.offset != progress.received {
            return Err(WireError::UnexpectedChunk);
        }
        progress.received = progress.received.saturating_add(len);
        let MediaProgress { declared, received } = *progress;
        if received > declared || (chunk.last && received != declared) {
            return Err(WireError::SizeMismatch { declared, received });
        }
        if chunk.last {
            self.media.remove(&chunk.capture);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits() -> Limits {
        Limits::new(16, 8, 20).unwrap()
    }

    fn stream() -> StreamId {
        StreamId::new(1).unwrap()
    }

    fn capture() -> CaptureId {
        CaptureId::new(1).unwrap()
    }

    fn msg(channel: Channel, seq: u64, payload: Payload) -> WireMessage {
        WireMessage {
            channel,
            seq,
            payload,
        }
    }

    fn hello(version: u32) -> Payload {
        Payload::Hello(Hello {
            proto_version: version,
            sensors: vec![Sensor::Microphone],
        })
    }

    fn begin(size: u64) -> Payload {
        Payload::MediaBegin(MediaBegin {
            capture: capture(),
            sensor: Sensor::Screen,
            descriptor: MediaDescriptor::image(1, 1),
            size,
            sha256: [0; 32],
        })
    }

    fn chunk(offset: u64, len: usize, last: bool) -> Payload {
        Payload::MediaChunk(MediaChunk {
            capture: capture(),
            offset,
            last,
            data: Bytes::from(vec![7; len]),
        })
    }

    #[test]
    fn rejects_incompatible_version() {
        let mut v = WireValidator::new(limits());
        assert_eq!(
            v.check(&msg(Channel::Control, 1, hello(PROTO_VERSION + 1))),
            Err(WireError::IncompatibleVersion {
                peer: PROTO_VERSION + 1,
                ours: PROTO_VERSION
            })
        );
        assert_eq!(
            v.check(&msg(Channel::Control, 1, hello(PROTO_VERSION))),
            Ok(())
        );
    }

    #[test]
    fn rejects_incompatible_welcome() {
        let mut v = WireValidator::new(limits());
        let welcome = Payload::Welcome(Welcome {
            proto_version: 0,
            session: SenseSessionId::new(1).unwrap(),
            epoch: LeaseEpoch::new(1).unwrap(),
            limits: limits(),
        });
        assert!(matches!(
            v.check(&msg(Channel::Control, 1, welcome)),
            Err(WireError::IncompatibleVersion { .. })
        ));
    }

    #[test]
    fn rejects_oversized_frame_and_speech_chunk() {
        let mut v = WireValidator::new(limits());
        let audio = |len| {
            Payload::AudioFrame(AudioFrame {
                stream: stream(),
                sample_rate: SampleRate::new(24_000).unwrap(),
                pts_samples: 0,
                data: Bytes::from(vec![0; len]),
            })
        };
        assert_eq!(v.check(&msg(Channel::Audio, 1, audio(16))), Ok(()));
        assert_eq!(
            v.check(&msg(Channel::Audio, 2, audio(17))),
            Err(WireError::FrameTooLarge { len: 17, max: 16 })
        );
        let speech = Payload::SpeechChunk(SpeechChunk {
            stream: stream(),
            pts_samples: 0,
            data: Bytes::from(vec![0; 17]),
        });
        assert!(matches!(
            v.check(&msg(Channel::Speech, 1, speech)),
            Err(WireError::FrameTooLarge { .. })
        ));
    }

    #[test]
    fn rejects_oversized_chunk_and_media() {
        let mut v = WireValidator::new(limits());
        assert_eq!(
            v.check(&msg(Channel::Media, 1, begin(21))),
            Err(WireError::MediaTooLarge { size: 21, max: 20 })
        );
        assert_eq!(v.check(&msg(Channel::Media, 1, begin(20))), Ok(()));
        assert_eq!(
            v.check(&msg(Channel::Media, 2, chunk(0, 9, false))),
            Err(WireError::ChunkTooLarge { len: 9, max: 8 })
        );
    }

    #[test]
    fn rejects_non_monotonic_seq_per_channel() {
        let mut v = WireValidator::new(limits());
        let beat = |seq| msg(Channel::Control, seq, Payload::Heartbeat { token: 0 });
        assert_eq!(v.check(&beat(5)), Ok(()));
        assert_eq!(
            v.check(&beat(5)),
            Err(WireError::NonMonotonicSeq {
                channel: Channel::Control,
                last: 5,
                got: 5
            })
        );
        assert!(v.check(&beat(4)).is_err());
        // Another channel has its own counter.
        assert_eq!(
            v.check(&msg(
                Channel::Audio,
                1,
                Payload::StopMic { stream: stream() }
            )),
            Ok(())
        );
        assert_eq!(v.check(&beat(6)), Ok(()));
    }

    #[test]
    fn rejects_size_mismatch() {
        let mut v = WireValidator::new(limits());
        assert_eq!(v.check(&msg(Channel::Media, 1, begin(10))), Ok(()));
        assert_eq!(v.check(&msg(Channel::Media, 2, chunk(0, 8, false))), Ok(()));
        // Last chunk ends short of the declared size.
        assert_eq!(
            v.check(&msg(Channel::Media, 3, chunk(8, 1, true))),
            Err(WireError::SizeMismatch {
                declared: 10,
                received: 9
            })
        );
    }

    #[test]
    fn rejects_overrun_of_declared_size() {
        let mut v = WireValidator::new(limits());
        assert_eq!(v.check(&msg(Channel::Media, 1, begin(4))), Ok(()));
        assert_eq!(
            v.check(&msg(Channel::Media, 2, chunk(0, 5, false))),
            Err(WireError::SizeMismatch {
                declared: 4,
                received: 5
            })
        );
    }

    #[test]
    fn accepts_a_whole_medium() {
        let mut v = WireValidator::new(limits());
        assert_eq!(v.check(&msg(Channel::Media, 1, begin(10))), Ok(()));
        assert_eq!(v.check(&msg(Channel::Media, 2, chunk(0, 8, false))), Ok(()));
        assert_eq!(v.check(&msg(Channel::Media, 3, chunk(8, 2, true))), Ok(()));
        // Medium finished: further chunks are unexpected.
        assert_eq!(
            v.check(&msg(Channel::Media, 4, chunk(10, 1, true))),
            Err(WireError::UnexpectedChunk)
        );
    }

    #[test]
    fn rejects_chunk_without_begin_or_out_of_order() {
        let mut v = WireValidator::new(limits());
        assert_eq!(
            v.check(&msg(Channel::Media, 1, chunk(0, 1, false))),
            Err(WireError::UnexpectedChunk)
        );
        assert_eq!(v.check(&msg(Channel::Media, 1, begin(10))), Ok(()));
        assert_eq!(
            v.check(&msg(Channel::Media, 2, chunk(3, 1, false))),
            Err(WireError::UnexpectedChunk)
        );
    }

    #[test]
    fn limits_reject_zero() {
        assert_eq!(Limits::new(0, 1, 1), Err(WireError::ZeroLimit));
        assert_eq!(Limits::new(1, 0, 1), Err(WireError::ZeroLimit));
        assert_eq!(Limits::new(1, 1, 0), Err(WireError::ZeroLimit));
        let l = limits();
        assert_eq!(
            (
                l.max_frame_bytes(),
                l.max_chunk_bytes(),
                l.max_media_bytes()
            ),
            (16, 8, 20)
        );
    }

    #[test]
    fn debug_of_data_bearing_messages_has_no_bytes() {
        let secret = Bytes::from_static(b"\x2a\x2a\x2a\x2a");
        let audio = Payload::AudioFrame(AudioFrame {
            stream: stream(),
            sample_rate: SampleRate::new(24_000).unwrap(),
            pts_samples: 0,
            data: secret.clone(),
        });
        let media = Payload::MediaChunk(MediaChunk {
            capture: capture(),
            offset: 0,
            last: false,
            data: secret.clone(),
        });
        let speech = Payload::SpeechChunk(SpeechChunk {
            stream: stream(),
            pts_samples: 0,
            data: secret,
        });
        for payload in [audio, media, speech] {
            let text = format!("{:?}", msg(Channel::Audio, 1, payload));
            assert!(!text.contains("42"), "{text}");
            assert!(!text.contains('*'), "{text}");
            assert!(text.contains("len: 4"), "{text}");
        }
    }

    #[test]
    fn sense_error_wraps_wire_error() {
        let error: crate::SenseError = WireError::ZeroLimit.into();
        assert!(matches!(
            error,
            crate::SenseError::Protocol(WireError::ZeroLimit)
        ));
    }
}

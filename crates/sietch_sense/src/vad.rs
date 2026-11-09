use crate::types::{PcmFrame, SenseError};

/// A change in whether someone is speaking. Positions are in samples of the stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VadEvent {
    /// Speech began at this sample.
    SpeechStart {
        /// Stream position.
        at_sample: u64,
    },
    /// Speech ended at this sample (the end of the last active frame).
    SpeechEnd {
        /// Stream position.
        at_sample: u64,
    },
}

/// A voice-activity detector fed with contiguous frames.
pub trait Vad: Send + std::fmt::Debug {
    /// Feeds the next frame; returns the event it caused, if any.
    fn push(&mut self, frame: &PcmFrame) -> Option<VadEvent>;
}

/// The knobs of [`EnergyVad`]; build with [`EnergyVadConfig::new`], which validates them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EnergyVadConfig {
    margin_db: f32,
    absolute_min_db: f32,
    initial_floor_db: f32,
    floor_alpha: f32,
    onset_frames: u32,
    hangover_samples: u64,
    min_speech_samples: u64,
}

impl EnergyVadConfig {
    /// A validated configuration.
    ///
    /// - `margin_db`: how far above the noise floor a frame must be to count as active (> 0).
    /// - `absolute_min_db`: the level below which a frame is never active (<= 0 dBFS).
    /// - `initial_floor_db`: the noise floor before any adaptation (<= 0 dBFS).
    /// - `floor_alpha`: the EMA weight of the noise floor, in (0, 1].
    /// - `onset_frames`: consecutive active frames needed before speech starts (>= 1).
    /// - `hangover_samples`: silence needed before speech ends.
    /// - `min_speech_samples`: the least active span that counts as speech.
    ///
    /// # Errors
    /// [`SenseError::InvalidRequest`] when a parameter is out of its range.
    pub fn new(
        margin_db: f32,
        absolute_min_db: f32,
        initial_floor_db: f32,
        floor_alpha: f32,
        onset_frames: u32,
        hangover_samples: u64,
        min_speech_samples: u64,
    ) -> Result<Self, SenseError> {
        let finite = [margin_db, absolute_min_db, initial_floor_db, floor_alpha]
            .iter()
            .all(|v| v.is_finite());
        if !finite
            || margin_db <= 0.0
            || absolute_min_db > 0.0
            || initial_floor_db > 0.0
            || floor_alpha <= 0.0
            || floor_alpha > 1.0
            || onset_frames == 0
        {
            return Err(SenseError::InvalidRequest("invalid vad configuration"));
        }
        Ok(Self {
            margin_db,
            absolute_min_db,
            initial_floor_db,
            floor_alpha,
            onset_frames,
            hangover_samples,
            min_speech_samples,
        })
    }
}

/// The level reported for a frame of pure silence, in dBFS.
const SILENCE_DB: f32 = -120.0;

#[derive(Debug, Clone, Copy)]
enum State {
    Idle,
    Onset {
        start: u64,
        frames: u32,
        last_end: u64,
    },
    Speech {
        last_active_end: u64,
    },
}

/// An energy-based detector: RMS in dBFS against an adaptive noise floor, with hysteresis.
#[derive(Debug)]
pub struct EnergyVad {
    config: EnergyVadConfig,
    floor_db: f32,
    state: State,
}

impl EnergyVad {
    /// A detector in the idle state.
    #[must_use]
    pub const fn new(config: EnergyVadConfig) -> Self {
        Self {
            floor_db: config.initial_floor_db,
            config,
            state: State::Idle,
        }
    }

    /// The current noise floor, in dBFS.
    #[must_use]
    pub const fn noise_floor_db(&self) -> f32 {
        self.floor_db
    }

    /// RMS of `samples` in dBFS; silence reads as -120 dBFS.
    #[must_use]
    pub fn rms_db(samples: &[f32]) -> f32 {
        if samples.is_empty() {
            return SILENCE_DB;
        }
        let sum: f64 = samples.iter().map(|s| f64::from(*s) * f64::from(*s)).sum();
        #[allow(clippy::as_conversions, clippy::cast_precision_loss)]
        let mean = sum / samples.len() as f64;
        if mean <= 0.0 {
            return SILENCE_DB;
        }
        #[allow(clippy::as_conversions, clippy::cast_possible_truncation)]
        let db = (10.0 * mean.log10()) as f32;
        db.max(SILENCE_DB)
    }

    fn is_active(&self, level_db: f32) -> bool {
        level_db > (self.floor_db + self.config.margin_db).max(self.config.absolute_min_db)
    }

    fn adapt_floor(&mut self, level_db: f32) {
        self.floor_db = self
            .config
            .floor_alpha
            .mul_add(level_db - self.floor_db, self.floor_db);
    }
}

impl Vad for EnergyVad {
    fn push(&mut self, frame: &PcmFrame) -> Option<VadEvent> {
        let level = Self::rms_db(frame.samples());
        let active = self.is_active(level);
        let start = frame.pts_samples();
        let end = start.saturating_add(u64::try_from(frame.len()).unwrap_or(u64::MAX));
        match self.state {
            State::Idle => {
                if active {
                    self.state = State::Onset {
                        start,
                        frames: 1,
                        last_end: end,
                    };
                    return self.confirm_onset();
                }
                self.adapt_floor(level);
                None
            }
            State::Onset {
                start: onset_start,
                frames,
                ..
            } => {
                if active {
                    self.state = State::Onset {
                        start: onset_start,
                        frames: frames.saturating_add(1),
                        last_end: end,
                    };
                    self.confirm_onset()
                } else {
                    self.state = State::Idle;
                    self.adapt_floor(level);
                    None
                }
            }
            State::Speech { last_active_end } => {
                if active {
                    self.state = State::Speech {
                        last_active_end: end,
                    };
                    None
                } else if end.saturating_sub(last_active_end) >= self.config.hangover_samples {
                    self.state = State::Idle;
                    Some(VadEvent::SpeechEnd {
                        at_sample: last_active_end,
                    })
                } else {
                    None
                }
            }
        }
    }
}

impl EnergyVad {
    const fn confirm_onset(&mut self) -> Option<VadEvent> {
        let State::Onset {
            start,
            frames,
            last_end,
        } = self.state
        else {
            return None;
        };
        if frames >= self.config.onset_frames
            && last_end.saturating_sub(start) >= self.config.min_speech_samples
        {
            self.state = State::Speech {
                last_active_end: last_end,
            };
            return Some(VadEvent::SpeechStart { at_sample: start });
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::SampleRate;

    const FRAME: usize = 480;

    fn rate() -> SampleRate {
        SampleRate::new(24_000).unwrap()
    }

    fn config() -> EnergyVadConfig {
        // 12 dB margin, -50 dBFS gate, 3 onset frames, 200 ms hangover, 100 ms min speech.
        EnergyVadConfig::new(12.0, -50.0, -60.0, 0.1, 3, 4_800, 2_400).unwrap()
    }

    /// Runs `segments` of `(amplitude, frames)` square-ish tone/noise through a fresh VAD.
    fn run(segments: &[(f32, usize)]) -> Vec<VadEvent> {
        let mut vad = EnergyVad::new(config());
        let mut events = Vec::new();
        let mut pts = 0_u64;
        for (amplitude, frames) in segments {
            for _ in 0..*frames {
                let samples: Vec<f32> = (0..FRAME)
                    .map(|i| if i % 2 == 0 { *amplitude } else { -*amplitude })
                    .collect();
                let frame = PcmFrame::new(samples, rate(), pts);
                events.extend(vad.push(&frame));
                pts += u64::try_from(FRAME).unwrap();
            }
        }
        events
    }

    #[test]
    fn silence_yields_no_event() {
        assert_eq!(run(&[(0.0, 200)]), Vec::new());
    }

    #[test]
    fn one_second_tone_starts_and_ends_at_expected_samples() {
        // 25 frames silence (12_000), 50 frames tone = 1 s (24_000), 100 frames silence.
        let events = run(&[(0.0, 25), (0.5, 50), (0.0, 100)]);
        assert_eq!(
            events,
            vec![
                VadEvent::SpeechStart { at_sample: 12_000 },
                VadEvent::SpeechEnd { at_sample: 36_000 },
            ]
        );
    }

    #[test]
    fn noise_below_the_gate_yields_none() {
        // -66 dBFS amplitude: below the -50 dBFS absolute gate.
        assert_eq!(run(&[(0.0005, 200)]), Vec::new());
    }

    #[test]
    fn hangover_bridges_short_gaps() {
        // Gap of 5 frames (2400 samples) < 4800 hangover: still one utterance.
        let events = run(&[(0.5, 10), (0.0, 5), (0.5, 10), (0.0, 100)]);
        assert_eq!(
            events,
            vec![
                VadEvent::SpeechStart { at_sample: 0 },
                VadEvent::SpeechEnd { at_sample: 12_000 },
            ]
        );
    }

    #[test]
    fn long_gap_splits_utterances() {
        let events = run(&[(0.5, 10), (0.0, 20), (0.5, 10), (0.0, 20)]);
        assert_eq!(events.len(), 4);
    }

    #[test]
    fn onset_frames_filters_clicks() {
        // 2 active frames < 3 onset frames.
        assert_eq!(run(&[(0.5, 2), (0.0, 100)]), Vec::new());
    }

    #[test]
    fn min_speech_gates_start() {
        let config = EnergyVadConfig::new(12.0, -50.0, -60.0, 0.1, 1, 4_800, 2_400).unwrap();
        let mut vad = EnergyVad::new(config);
        let loud = PcmFrame::new(vec![0.5; FRAME], rate(), 0);
        // One 480-sample frame is below the 2400-sample minimum.
        assert_eq!(vad.push(&loud), None);
    }

    #[test]
    fn is_deterministic() {
        let script = [(0.0, 10), (0.4, 40), (0.0, 60)];
        assert_eq!(run(&script), run(&script));
    }

    #[test]
    fn config_rejects_invalid_values() {
        let bad = [
            EnergyVadConfig::new(0.0, -50.0, -60.0, 0.1, 1, 0, 0),
            EnergyVadConfig::new(6.0, 1.0, -60.0, 0.1, 1, 0, 0),
            EnergyVadConfig::new(6.0, -50.0, 1.0, 0.1, 1, 0, 0),
            EnergyVadConfig::new(6.0, -50.0, -60.0, 0.0, 1, 0, 0),
            EnergyVadConfig::new(6.0, -50.0, -60.0, 1.5, 1, 0, 0),
            EnergyVadConfig::new(6.0, -50.0, -60.0, 0.1, 0, 0, 0),
            EnergyVadConfig::new(f32::NAN, -50.0, -60.0, 0.1, 1, 0, 0),
        ];
        assert!(bad.iter().all(Result::is_err));
    }

    #[test]
    fn rms_of_empty_and_silent_is_silence_floor() {
        assert!((EnergyVad::rms_db(&[]) - SILENCE_DB).abs() < f32::EPSILON);
        assert!((EnergyVad::rms_db(&[0.0; 4]) - SILENCE_DB).abs() < f32::EPSILON);
        assert!(EnergyVad::rms_db(&[1.0; 4]).abs() < 0.001);
    }

    #[test]
    fn floor_adapts_while_idle() {
        let mut vad = EnergyVad::new(config());
        let before = vad.noise_floor_db();
        let quiet = PcmFrame::new(vec![0.0; FRAME], rate(), 0);
        assert_eq!(vad.push(&quiet), None);
        assert!(vad.noise_floor_db() < before);
    }
}

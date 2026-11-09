use std::time::Duration;

/// What a sensed medium is, without its bytes and without any token cost: enough to log it,
/// meter it or show it, never enough to rebuild it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MediaDescriptor {
    /// A stretch of mono audio.
    Audio {
        /// How long it plays.
        duration: Duration,
        /// Samples per second.
        sample_rate: u32,
    },
    /// A still image.
    Image {
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
    },
}

impl MediaDescriptor {
    /// The audio made of `samples` samples at `sample_rate` samples per second. A zero
    /// `sample_rate` gives a zero duration.
    #[must_use]
    pub fn audio(samples: u64, sample_rate: u32) -> Self {
        let duration = if sample_rate == 0 {
            Duration::ZERO
        } else {
            let rate = u64::from(sample_rate);
            let secs = samples / rate;
            let rest = samples % rate;
            // `rest < rate <= u32::MAX`, so `rest * 1e9` fits in a u64.
            let nanos = rest * 1_000_000_000 / rate;
            Duration::new(secs, u32::try_from(nanos).unwrap_or(0))
        };
        Self::Audio {
            duration,
            sample_rate,
        }
    }

    /// An image of `width` by `height` pixels.
    #[must_use]
    pub const fn image(width: u32, height: u32) -> Self {
        Self::Image { width, height }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_duration_is_samples_over_rate() {
        let MediaDescriptor::Audio { duration, .. } = MediaDescriptor::audio(36_000, 24_000) else {
            return;
        };
        assert_eq!(duration, Duration::from_millis(1500));
    }

    #[test]
    fn zero_rate_gives_zero_duration() {
        let MediaDescriptor::Audio { duration, .. } = MediaDescriptor::audio(10, 0) else {
            return;
        };
        assert_eq!(duration, Duration::ZERO);
    }

    #[test]
    fn image_keeps_its_dimensions() {
        assert_eq!(
            MediaDescriptor::image(4, 3),
            MediaDescriptor::Image {
                width: 4,
                height: 3
            }
        );
    }
}

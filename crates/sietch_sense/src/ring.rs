use std::{
    num::NonZeroU16,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::{SyncSender, TrySendError},
    },
};

use rubato::{Fft, FixedSync, Resampler, audioadapter_buffers::direct::InterleavedSlice};

use crate::{
    types::{PcmFrame, SampleRate, SenseError},
    vad::{Vad, VadEvent},
};

/// Length of one output frame, in milliseconds.
pub const FRAME_MILLIS: u32 = 20;

/// Native frames the pump reads from the ring per step, at most.
const READ_BLOCK_FRAMES: usize = 4_096;

#[derive(Debug, Default)]
struct Shared {
    overruns: AtomicU64,
    underruns: AtomicU64,
    flushes: AtomicU64,
    written: AtomicU64,
    flush_mark: AtomicU64,
}

/// A read-only snapshot of a ring's counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RingCounters {
    /// Blocks dropped because the ring was full.
    pub overruns: u64,
    /// Reads that had to be completed with silence.
    pub underruns: u64,
    /// Flushes requested.
    pub flushes: u64,
}

/// Creates an SPSC ring of `capacity` samples, pre-allocated here, outside any callback.
///
/// # Errors
/// [`SenseError::InvalidRequest`] when `capacity` is zero.
pub fn audio_ring(
    capacity: usize,
) -> Result<(RingProducer, RingConsumer, RingControl), SenseError> {
    if capacity == 0 {
        return Err(SenseError::InvalidRequest("ring capacity must not be zero"));
    }
    let (producer, consumer) = rtrb::RingBuffer::new(capacity);
    let shared = Arc::new(Shared::default());
    Ok((
        RingProducer {
            inner: producer,
            shared: Arc::clone(&shared),
        },
        RingConsumer {
            inner: consumer,
            shared: Arc::clone(&shared),
            consumed: 0,
        },
        RingControl { shared },
    ))
}

/// The real-time side that writes. Its write path does not allocate, lock, log or await.
#[derive(Debug)]
pub struct RingProducer {
    inner: rtrb::Producer<f32>,
    shared: Arc<Shared>,
}

impl RingProducer {
    /// Writes `block` whole, or drops it entirely and counts an overrun when it does not fit.
    /// Returns whether it was written.
    pub fn write(&mut self, block: &[f32]) -> bool {
        if self.inner.push_entire_slice(block).is_err() {
            self.shared.overruns.fetch_add(1, Ordering::Relaxed);
            return false;
        }
        let len = u64::try_from(block.len()).unwrap_or(u64::MAX);
        self.shared.written.fetch_add(len, Ordering::Release);
        true
    }

    /// The counters.
    #[must_use]
    pub fn counters(&self) -> RingCounters {
        self.shared.counters()
    }
}

/// The side that reads.
#[derive(Debug)]
pub struct RingConsumer {
    inner: rtrb::Consumer<f32>,
    shared: Arc<Shared>,
    consumed: u64,
}

impl RingConsumer {
    fn apply_flush(&mut self) {
        let mark = self.shared.flush_mark.load(Ordering::Acquire);
        if mark > self.consumed {
            let wanted = usize::try_from(mark - self.consumed).unwrap_or(usize::MAX);
            let n = wanted.min(self.inner.slots());
            if let Ok(chunk) = self.inner.read_chunk(n) {
                chunk.commit_all();
                self.consumed += u64::try_from(n).unwrap_or(0);
            }
        }
    }

    /// Samples ready to read, after applying any pending flush.
    pub fn available(&mut self) -> usize {
        self.apply_flush();
        self.inner.slots()
    }

    /// Reads up to `out.len()` samples without padding; returns how many were read.
    pub fn read_available(&mut self, out: &mut [f32]) -> usize {
        self.apply_flush();
        let (popped, _) = self.inner.pop_partial_slice(out);
        let n = popped.len();
        self.consumed += u64::try_from(n).unwrap_or(0);
        n
    }

    /// Fills `out`, completing with silence when the ring runs dry and counting one
    /// underrun for the call. Returns how many real samples were read.
    pub fn read_or_silence(&mut self, out: &mut [f32]) -> usize {
        let n = self.read_available(out);
        if n < out.len() {
            out[n..].fill(0.0);
            self.shared.underruns.fetch_add(1, Ordering::Relaxed);
        }
        n
    }

    /// Counts an underrun without reading (a device callback that found nothing to play).
    pub fn note_underrun(&self) {
        self.shared.underruns.fetch_add(1, Ordering::Relaxed);
    }

    /// The counters.
    #[must_use]
    pub fn counters(&self) -> RingCounters {
        self.shared.counters()
    }
}

/// A cloneable handle to flush a ring and read its counters from any thread.
#[derive(Debug, Clone)]
pub struct RingControl {
    shared: Arc<Shared>,
}

impl RingControl {
    /// Discards everything written so far; the consumer applies it on its next read, and what
    /// is written afterwards plays in order.
    pub fn flush(&self) {
        let written = self.shared.written.load(Ordering::Acquire);
        self.shared.flush_mark.fetch_max(written, Ordering::AcqRel);
        self.shared.flushes.fetch_add(1, Ordering::Relaxed);
    }

    /// The counters.
    #[must_use]
    pub fn counters(&self) -> RingCounters {
        self.shared.counters()
    }
}

impl Shared {
    fn counters(&self) -> RingCounters {
        RingCounters {
            overruns: self.overruns.load(Ordering::Relaxed),
            underruns: self.underruns.load(Ordering::Relaxed),
            flushes: self.flushes.load(Ordering::Relaxed),
        }
    }
}

/// What the pump sends downstream.
#[derive(Debug, Clone, PartialEq)]
pub enum PumpItem {
    /// A 20 ms mono frame at the target rate.
    Frame(PcmFrame),
    /// A voice-activity event.
    Vad(VadEvent),
}

/// What one [`CapturePump::pump_once`] step did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PumpReport {
    /// Frames produced.
    pub frames: usize,
    /// Items dropped because the output was full.
    pub dropped: usize,
}

/// The format of the native capture feeding the pump.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PumpFormat {
    /// The device's rate.
    pub native_rate: SampleRate,
    /// The device's interleaved channels.
    pub channels: NonZeroU16,
    /// The rate to deliver.
    pub target_rate: SampleRate,
}

/// Turns native-rate interleaved capture into mono, resampled, 20 ms framed audio with VAD.
pub struct CapturePump {
    consumer: RingConsumer,
    channels: usize,
    channels_f32: f32,
    target_rate: SampleRate,
    frame_len: usize,
    resampler: Option<Fft<f32>>,
    vad: Box<dyn Vad>,
    out: SyncSender<PumpItem>,
    read_buf: Vec<f32>,
    mono: Vec<f32>,
    resampled: Vec<f32>,
    pending: Vec<f32>,
    next_pts: u64,
    dropped: u64,
}

impl std::fmt::Debug for CapturePump {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CapturePump")
            .field("target_rate", &self.target_rate)
            .field("next_pts", &self.next_pts)
            .field("dropped", &self.dropped)
            .finish_non_exhaustive()
    }
}

impl CapturePump {
    /// A pump reading `consumer` and sending to `out`.
    ///
    /// # Errors
    /// [`SenseError::InvalidRequest`] when the target rate is not a whole number of samples per
    /// 20 ms frame; [`SenseError::Platform`] when the resampler cannot be built.
    pub fn new(
        format: PumpFormat,
        consumer: RingConsumer,
        vad: Box<dyn Vad>,
        out: SyncSender<PumpItem>,
    ) -> Result<Self, SenseError> {
        let target = format.target_rate.hz();
        if !target.is_multiple_of(1_000 / FRAME_MILLIS) {
            return Err(SenseError::InvalidRequest(
                "target rate must be a whole number of samples per 20 ms",
            ));
        }
        let frame_len = usize::try_from(target / (1_000 / FRAME_MILLIS))
            .map_err(|_| SenseError::InvalidRequest("frame length overflow"))?;
        let native = usize::try_from(format.native_rate.hz())
            .map_err(|_| SenseError::InvalidRequest("native rate overflow"))?;
        let resampler = if format.native_rate == format.target_rate {
            None
        } else {
            let chunk = native / 50;
            Some(
                Fft::<f32>::new(
                    native,
                    usize::try_from(target)
                        .map_err(|_| SenseError::InvalidRequest("target rate overflow"))?,
                    chunk,
                    1,
                    FixedSync::Both,
                )
                .map_err(|e| SenseError::Platform(e.to_string()))?,
            )
        };
        let channels = usize::from(format.channels.get());
        let scratch = vec![0.0; resampler.as_ref().map_or(0, Resampler::output_frames_max)];
        Ok(Self {
            consumer,
            channels,
            channels_f32: f32::from(format.channels.get()),
            target_rate: format.target_rate,
            frame_len,
            resampler,
            vad,
            out,
            read_buf: vec![0.0; READ_BLOCK_FRAMES * channels],
            mono: Vec::with_capacity(READ_BLOCK_FRAMES * 2),
            resampled: scratch,
            pending: Vec::with_capacity(frame_len * 4),
            next_pts: 0,
            dropped: 0,
        })
    }

    /// Items dropped so far because the output was full.
    #[must_use]
    pub const fn dropped(&self) -> u64 {
        self.dropped
    }

    /// Drains what the ring holds (up to one block), converts it and sends the frames.
    ///
    /// # Errors
    /// [`SenseError::Platform`] when the resampler fails; [`SenseError::LinkLost`] when the
    /// receiver is gone.
    pub fn pump_once(&mut self) -> Result<PumpReport, SenseError> {
        let mut report = PumpReport::default();
        let ready =
            (self.consumer.available().min(self.read_buf.len()) / self.channels) * self.channels;
        if ready > 0 {
            let got = self.consumer.read_available(&mut self.read_buf[..ready]);
            for native in self.read_buf[..got].chunks_exact(self.channels) {
                self.mono
                    .push(native.iter().sum::<f32>() / self.channels_f32);
            }
        }
        self.resample()?;
        while self.pending.len() >= self.frame_len {
            let samples: Vec<f32> = self.pending.drain(..self.frame_len).collect();
            let frame = PcmFrame::new(samples, self.target_rate, self.next_pts);
            self.next_pts += u64::try_from(self.frame_len).unwrap_or(0);
            let event = self.vad.push(&frame);
            report.frames += 1;
            self.send(PumpItem::Frame(frame), &mut report)?;
            if let Some(event) = event {
                self.send(PumpItem::Vad(event), &mut report)?;
            }
        }
        Ok(report)
    }

    fn resample(&mut self) -> Result<(), SenseError> {
        let Some(resampler) = self.resampler.as_mut() else {
            self.pending.append(&mut self.mono);
            return Ok(());
        };
        let mut start = 0;
        loop {
            let need = resampler.input_frames_next();
            if self.mono.len() - start < need {
                break;
            }
            let produce = resampler.output_frames_next();
            let input = InterleavedSlice::new(&self.mono[start..start + need], 1, need)
                .map_err(|e| SenseError::Platform(e.to_string()))?;
            let mut output = InterleavedSlice::new_mut(&mut self.resampled[..produce], 1, produce)
                .map_err(|e| SenseError::Platform(e.to_string()))?;
            let (consumed, written) = resampler
                .process_into_buffer(&input, &mut output, None)
                .map_err(|e| SenseError::Platform(e.to_string()))?;
            start += consumed;
            self.pending.extend_from_slice(&self.resampled[..written]);
        }
        self.mono.drain(..start);
        Ok(())
    }

    fn send(&mut self, item: PumpItem, report: &mut PumpReport) -> Result<(), SenseError> {
        match self.out.try_send(item) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => {
                self.dropped += 1;
                report.dropped += 1;
                Ok(())
            }
            Err(TrySendError::Disconnected(_)) => Err(SenseError::LinkLost),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, sync_channel};

    use super::*;
    use crate::vad::{EnergyVad, EnergyVadConfig};

    fn rate(hz: u32) -> SampleRate {
        SampleRate::new(hz).unwrap()
    }

    fn vad() -> Box<dyn Vad> {
        Box::new(EnergyVad::new(
            EnergyVadConfig::new(12.0, -50.0, -60.0, 0.1, 3, 4_800, 2_400).unwrap(),
        ))
    }

    fn drain(rx: &Receiver<PumpItem>) -> Vec<PumpItem> {
        rx.try_iter().collect()
    }

    #[test]
    fn full_ring_counts_overrun_without_blocking() {
        let (mut producer, mut consumer, control) = audio_ring(4).unwrap();
        assert!(producer.write(&[1.0, 2.0, 3.0]));
        assert!(!producer.write(&[4.0, 5.0]));
        assert_eq!(control.counters().overruns, 1);
        assert_eq!(producer.counters().overruns, 1);
        let mut out = [0.0; 3];
        assert_eq!(consumer.read_available(&mut out), 3);
        assert_eq!(out, [1.0, 2.0, 3.0]);
    }

    #[test]
    fn empty_ring_fills_silence_and_counts_underrun() {
        let (mut producer, mut consumer, control) = audio_ring(8).unwrap();
        assert!(producer.write(&[1.0, 2.0]));
        let mut out = [9.0; 4];
        assert_eq!(consumer.read_or_silence(&mut out), 2);
        assert_eq!(out, [1.0, 2.0, 0.0, 0.0]);
        assert_eq!(control.counters().underruns, 1);
        assert_eq!(consumer.counters().underruns, 1);
        // A full read is not an underrun.
        assert!(producer.write(&[3.0]));
        let mut one = [0.0; 1];
        assert_eq!(consumer.read_or_silence(&mut one), 1);
        assert_eq!(control.counters().underruns, 1);
        consumer.note_underrun();
        assert_eq!(control.counters().underruns, 2);
    }

    #[test]
    fn flush_empties_and_playback_resumes_in_order() {
        let (mut producer, mut consumer, control) = audio_ring(16).unwrap();
        assert!(producer.write(&[1.0, 2.0, 3.0]));
        let mut one = [0.0; 1];
        assert_eq!(consumer.read_available(&mut one), 1);
        control.flush();
        assert!(producer.write(&[7.0, 8.0]));
        let mut out = [0.0; 4];
        assert_eq!(consumer.read_available(&mut out), 2);
        assert_eq!(&out[..2], &[7.0, 8.0]);
        assert_eq!(control.counters().flushes, 1);
        assert_eq!(consumer.available(), 0);
    }

    #[test]
    fn zero_capacity_is_rejected() {
        assert!(audio_ring(0).is_err());
    }

    #[test]
    fn stereo_48k_becomes_mono_24k_frames_of_480_with_contiguous_pts() {
        let (mut producer, consumer, _control) = audio_ring(1 << 18).unwrap();
        let (tx, rx) = sync_channel(1_000);
        let format = PumpFormat {
            native_rate: rate(48_000),
            channels: NonZeroU16::new(2).unwrap(),
            target_rate: rate(24_000),
        };
        let mut pump = CapturePump::new(format, consumer, vad(), tx).unwrap();
        // 1 s of stereo 440 Hz tone, written in 10 ms callbacks.
        let mut block = Vec::new();
        for n in 0..100_u32 {
            block.clear();
            for i in 0..480_u32 {
                let t = f32::from(u16::try_from(n * 480 + i).unwrap_or(0));
                let s = (t * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.5;
                block.extend([s, s]);
            }
            assert!(producer.write(&block));
            pump.pump_once().unwrap();
        }
        let frames: Vec<PcmFrame> = drain(&rx)
            .into_iter()
            .filter_map(|item| match item {
                PumpItem::Frame(f) => Some(f),
                PumpItem::Vad(_) => None,
            })
            .collect();
        assert!(frames.len() >= 40, "got {}", frames.len());
        for (i, frame) in frames.iter().enumerate() {
            assert_eq!(frame.len(), 480);
            assert_eq!(frame.sample_rate().hz(), 24_000);
            assert_eq!(frame.pts_samples(), u64::try_from(i * 480).unwrap());
        }
    }

    #[test]
    fn same_rate_skips_resampling_and_downmixes() {
        let (mut producer, consumer, _control) = audio_ring(4_096).unwrap();
        let (tx, rx) = sync_channel(8);
        let format = PumpFormat {
            native_rate: rate(24_000),
            channels: NonZeroU16::new(2).unwrap(),
            target_rate: rate(24_000),
        };
        let mut pump = CapturePump::new(format, consumer, vad(), tx).unwrap();
        let block: Vec<f32> = (0..480).flat_map(|_| [0.2, 0.4]).collect();
        assert!(producer.write(&block));
        let report = pump.pump_once().unwrap();
        assert_eq!(report.frames, 1);
        let items = drain(&rx);
        let Some(PumpItem::Frame(frame)) = items.first() else {
            unreachable!("the first item is a frame");
        };
        assert!(frame.samples().iter().all(|s| (s - 0.3).abs() < 1e-6));
    }

    #[test]
    fn full_output_drops_newest_and_counts() {
        let (mut producer, consumer, _control) = audio_ring(8_192).unwrap();
        let (tx, rx) = sync_channel(1);
        let format = PumpFormat {
            native_rate: rate(24_000),
            channels: NonZeroU16::new(1).unwrap(),
            target_rate: rate(24_000),
        };
        let mut pump = CapturePump::new(format, consumer, vad(), tx).unwrap();
        assert!(producer.write(&[0.0; 480 * 3]));
        let report = pump.pump_once().unwrap();
        assert_eq!(report.frames, 3);
        assert_eq!(report.dropped, 2);
        assert_eq!(pump.dropped(), 2);
        assert_eq!(drain(&rx).len(), 1);
    }

    #[test]
    fn dropped_receiver_is_link_lost() {
        let (mut producer, consumer, _control) = audio_ring(8_192).unwrap();
        let (tx, rx) = sync_channel(1);
        drop(rx);
        let format = PumpFormat {
            native_rate: rate(24_000),
            channels: NonZeroU16::new(1).unwrap(),
            target_rate: rate(24_000),
        };
        let mut pump = CapturePump::new(format, consumer, vad(), tx).unwrap();
        assert!(producer.write(&[0.0; 480]));
        assert_eq!(pump.pump_once(), Err(SenseError::LinkLost));
    }

    #[test]
    fn rejects_target_rates_without_whole_frames() {
        let (_producer, consumer, _control) = audio_ring(16).unwrap();
        let (tx, _rx) = sync_channel(1);
        let format = PumpFormat {
            native_rate: rate(48_000),
            channels: NonZeroU16::new(1).unwrap(),
            target_rate: rate(11_025),
        };
        assert!(CapturePump::new(format, consumer, vad(), tx).is_err());
    }

    #[test]
    fn pump_emits_vad_events_after_the_frame() {
        let (mut producer, consumer, _control) = audio_ring(1 << 16).unwrap();
        let (tx, rx) = sync_channel(64);
        let format = PumpFormat {
            native_rate: rate(24_000),
            channels: NonZeroU16::new(1).unwrap(),
            target_rate: rate(24_000),
        };
        let mut pump = CapturePump::new(format, consumer, vad(), tx).unwrap();
        let tone: Vec<f32> = (0..480)
            .map(|i| if i % 2 == 0 { 0.5 } else { -0.5 })
            .collect();
        for _ in 0..5 {
            assert!(producer.write(&tone));
        }
        pump.pump_once().unwrap();
        let items = drain(&rx);
        assert!(items.contains(&PumpItem::Vad(VadEvent::SpeechStart { at_sample: 0 })));
    }
}

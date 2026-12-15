//! Pure-Rust resampling pipeline: any input sample rate and channel count is
//! converted to 16 kHz mono `i16`, sliced into exact 40 ms (640-sample) frames.
//!
//! Built on the `rubato 5.1.1` `Fft` resampler with a fixed input chunk size
//! (`FixedSync::Input`). When the input already is 16 kHz the samples pass
//! through without a resampler.

use std::collections::VecDeque;

use rubato::audioadapter::{Adapter, AdapterMut};
use rubato::audioadapter_buffers::owned::InterleavedOwned;
use rubato::{Fft, FixedSync, Indexing, Resampler};

/// Sample rate expected by the streaming ASR service.
pub const TARGET_SAMPLE_RATE: u32 = 16_000;
/// Samples per output frame (40 ms at 16 kHz).
pub const FRAME_SAMPLES: usize = 640;
/// Duration of one output frame.
pub const FRAME_MILLIS: u64 = 40;
/// Input frames handed to the resampler per call.
const RESAMPLER_CHUNK: usize = 1024;
/// Level floor: -60 dBFS RMS maps to a level of `0.0`.
const LEVEL_FLOOR_DB: f32 = -60.0;

/// One 40 ms frame of 16 kHz mono PCM plus its normalized input level.
#[derive(Debug, Clone, PartialEq)]
pub struct PcmFrame {
    pub samples: Vec<i16>,
    /// Normalized RMS level in `0.0..=1.0` (`0.0` = -60 dBFS or silence).
    pub level: f32,
}

/// Converts interleaved `f32` input samples (any rate, any channel count) into
/// [`PcmFrame`]s.
pub struct FrameResampler {
    input_rate: u32,
    channels: usize,
    resampler: Option<Fft<f32>>,
    input_chunk: usize,
    mono: Vec<f32>,
    pending: VecDeque<f32>,
    input_buf: InterleavedOwned<f32>,
    output_buf: InterleavedOwned<f32>,
}

impl std::fmt::Debug for FrameResampler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FrameResampler")
            .field("input_rate", &self.input_rate)
            .field("channels", &self.channels)
            .field("resampling", &self.resampler.is_some())
            .field("input_chunk", &self.input_chunk)
            .field("pending_samples", &self.pending_samples())
            .finish()
    }
}

impl FrameResampler {
    pub fn new(input_rate: u32, channels: u16) -> Result<Self, String> {
        if input_rate == 0 {
            return Err("Input sample rate must be positive".to_string());
        }
        let channels = channels.max(1) as usize;
        let (resampler, input_chunk, output_capacity) = if input_rate == TARGET_SAMPLE_RATE {
            (None, RESAMPLER_CHUNK, RESAMPLER_CHUNK)
        } else {
            let resampler = Fft::<f32>::new(
                input_rate as usize,
                TARGET_SAMPLE_RATE as usize,
                RESAMPLER_CHUNK,
                1,
                FixedSync::Input,
            )
            .map_err(|err| {
                format!(
                    "Failed to build the {input_rate} Hz → {TARGET_SAMPLE_RATE} Hz resampler: {err}"
                )
            })?;
            let input_chunk = resampler.input_frames_max();
            let output_capacity = resampler.output_frames_max();
            (Some(resampler), input_chunk, output_capacity)
        };
        Ok(Self {
            input_rate,
            channels,
            resampler,
            input_chunk,
            mono: Vec::new(),
            pending: VecDeque::new(),
            input_buf: InterleavedOwned::new(0.0, 1, input_chunk),
            output_buf: InterleavedOwned::new(0.0, 1, output_capacity),
        })
    }

    pub fn input_rate(&self) -> u32 {
        self.input_rate
    }

    pub fn channels(&self) -> u16 {
        self.channels as u16
    }

    /// Samples still buffered and not yet framed.
    pub fn pending_samples(&self) -> usize {
        self.pending.len() + self.mono.len()
    }

    /// Feeds interleaved input samples and returns every completed frame.
    pub fn push(&mut self, interleaved: &[f32]) -> Vec<PcmFrame> {
        self.downmix(interleaved);
        self.resample_pending();
        self.take_frames()
    }

    /// Drains the resampler delay and emits the remaining samples as a final
    /// zero-padded frame, so no tail audio is dropped.
    pub fn flush(&mut self) -> Vec<PcmFrame> {
        if let Some(resampler) = self.resampler.as_mut() {
            let chunk = self.input_chunk;
            let valid = self.mono.len().min(chunk);
            write_input(&mut self.input_buf, &self.mono[..valid]);
            zero_input_from(&mut self.input_buf, valid);
            self.mono.clear();
            let indexing = Indexing::new().partial_len(valid);
            Self::process_chunk(
                resampler,
                &self.input_buf,
                &mut self.output_buf,
                &mut self.pending,
                Some(&indexing),
            );
            // The end of the audio is still inside the resampler. One chunk yields at
            // most `output_frames_max` frames, so `delay / frames + 1` silent chunks
            // push every buffered sample out.
            let zero_chunks = resampler.output_delay() / self.output_buf.frames().max(1) + 1;
            for _ in 0..zero_chunks {
                Self::process_chunk(
                    resampler,
                    &self.input_buf,
                    &mut self.output_buf,
                    &mut self.pending,
                    None,
                );
            }
        } else {
            self.pending.extend(self.mono.drain(..));
        }
        let mut frames = self.take_frames();
        if !self.pending.is_empty() {
            let mut samples: Vec<i16> = self
                .pending
                .drain(..)
                .map(sample_to_i16)
                .collect::<Vec<_>>();
            samples.resize(FRAME_SAMPLES, 0);
            frames.push(PcmFrame {
                level: frame_level(&samples),
                samples,
            });
        }
        frames
    }

    /// Discards buffered audio (used after an input stream was rebuilt).
    pub fn reset(&mut self) {
        self.mono.clear();
        self.pending.clear();
        if let Some(resampler) = self.resampler.as_mut() {
            resampler.reset();
        }
    }

    fn downmix(&mut self, samples: &[f32]) {
        if self.channels <= 1 {
            self.mono
                .extend(samples.iter().map(|sample| sanitize(*sample)));
            return;
        }
        let channels = self.channels as f32;
        self.mono.extend(
            samples
                .chunks_exact(self.channels)
                .map(|frame| sanitize(frame.iter().sum::<f32>() / channels)),
        );
    }

    fn resample_pending(&mut self) {
        let Some(resampler) = self.resampler.as_mut() else {
            self.pending.extend(self.mono.drain(..));
            return;
        };
        let chunk = self.input_chunk;
        let mut consumed = 0usize;
        while self.mono.len() - consumed >= chunk {
            write_input(&mut self.input_buf, &self.mono[consumed..consumed + chunk]);
            Self::process_chunk(
                resampler,
                &self.input_buf,
                &mut self.output_buf,
                &mut self.pending,
                None,
            );
            consumed += chunk;
        }
        self.mono.drain(..consumed);
    }

    fn process_chunk(
        resampler: &mut Fft<f32>,
        input: &InterleavedOwned<f32>,
        output: &mut InterleavedOwned<f32>,
        pending: &mut VecDeque<f32>,
        indexing: Option<&Indexing>,
    ) {
        match resampler.process_into_buffer(input, output, indexing) {
            Ok((_, written)) => {
                for frame in 0..written {
                    if let Some(sample) = output.read_sample(0, frame) {
                        pending.push_back(sample);
                    }
                }
            }
            Err(err) => {
                tracing::warn!(error = %err, "Resampler rejected a chunk; the chunk is dropped");
            }
        }
    }

    fn take_frames(&mut self) -> Vec<PcmFrame> {
        let mut frames = Vec::new();
        while self.pending.len() >= FRAME_SAMPLES {
            let samples: Vec<i16> = self
                .pending
                .drain(..FRAME_SAMPLES)
                .map(sample_to_i16)
                .collect();
            frames.push(PcmFrame {
                level: frame_level(&samples),
                samples,
            });
        }
        frames
    }
}

/// Writes `samples` into the first frames of the mono input buffer.
fn write_input(input: &mut InterleavedOwned<f32>, samples: &[f32]) {
    for (frame, sample) in samples.iter().enumerate() {
        let _ = input.write_sample(0, frame, sample);
    }
}

/// Zeroes the input buffer frames from `start` on.
fn zero_input_from(input: &mut InterleavedOwned<f32>, start: usize) {
    for frame in start..input.frames() {
        let _ = input.write_sample(0, frame, &0.0);
    }
}

fn sanitize(sample: f32) -> f32 {
    if sample.is_nan() {
        0.0
    } else {
        sample.clamp(-1.0, 1.0)
    }
}

fn sample_to_i16(sample: f32) -> i16 {
    (sanitize(sample) * f32::from(i16::MAX)).round() as i16
}

/// Normalized RMS level of a frame: `(dBFS + 60) / 60`, clamped to `0.0..=1.0`.
pub fn frame_level(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let scale = 1.0 / f32::from(i16::MAX);
    let sum: f32 = samples
        .iter()
        .map(|sample| {
            let value = f32::from(*sample) * scale;
            value * value
        })
        .sum();
    let rms = (sum / samples.len() as f32).sqrt();
    if rms <= 1e-6 {
        return 0.0;
    }
    ((20.0 * rms.log10() - LEVEL_FLOOR_DB) / -LEVEL_FLOOR_DB).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Interleaved samples of a sine wave lasting `seconds`.
    fn sine(rate: u32, channels: u16, frequency: f64, amplitude: f64, seconds: f64) -> Vec<f32> {
        let frames = (f64::from(rate) * seconds) as usize;
        let mut out = Vec::with_capacity(frames * channels as usize);
        for frame in 0..frames {
            let value = amplitude
                * (2.0 * std::f64::consts::PI * frequency * frame as f64 / f64::from(rate)).sin();
            for _ in 0..channels {
                out.push(value as f32);
            }
        }
        out
    }

    fn push_in_chunks(
        resampler: &mut FrameResampler,
        samples: &[f32],
        channels: u16,
    ) -> Vec<PcmFrame> {
        let chunk = 480 * channels.max(1) as usize;
        let mut frames = Vec::new();
        for block in samples.chunks(chunk) {
            frames.extend(resampler.push(block));
        }
        frames.extend(resampler.flush());
        frames
    }

    fn flatten(frames: &[PcmFrame]) -> Vec<f32> {
        frames
            .iter()
            .flat_map(|frame| frame.samples.iter())
            .map(|sample| f32::from(*sample) / f32::from(i16::MAX))
            .collect()
    }

    fn peak(samples: &[f32], skip: usize) -> f32 {
        samples
            .iter()
            .skip(skip)
            .take(samples.len().saturating_sub(2 * skip))
            .map(|sample| sample.abs())
            .fold(0.0, f32::max)
    }

    #[test]
    fn resamples_48k_stereo_to_16k_frames() {
        let input = sine(48_000, 2, 1_000.0, 0.5, 1.0);
        let mut resampler = FrameResampler::new(48_000, 2).unwrap();
        assert_eq!(resampler.input_rate(), 48_000);
        let frames = push_in_chunks(&mut resampler, &input, 2);

        assert!(frames
            .iter()
            .all(|frame| frame.samples.len() == FRAME_SAMPLES));
        let output = flatten(&frames);
        assert_eq!(output.len(), frames.len() * FRAME_SAMPLES);
        assert!(
            (15_300..=16_700).contains(&output.len()),
            "expected about 16000 samples, got {}",
            output.len()
        );
        let amplitude = peak(&output, 2_000);
        assert!(
            (0.45..=0.55).contains(&amplitude),
            "expected amplitude near 0.5, got {amplitude}"
        );
        assert!(frames.iter().any(|frame| frame.level > 0.8));
    }

    #[test]
    fn resamples_44100_mono_to_16k_frames() {
        let input = sine(44_100, 1, 440.0, 0.8, 1.0);
        let mut resampler = FrameResampler::new(44_100, 1).unwrap();
        let frames = push_in_chunks(&mut resampler, &input, 1);

        let output = flatten(&frames);
        assert!(
            (15_300..=16_700).contains(&output.len()),
            "expected about 16000 samples, got {}",
            output.len()
        );
        let amplitude = peak(&output, 2_000);
        assert!(
            (0.74..=0.86).contains(&amplitude),
            "expected amplitude near 0.8, got {amplitude}"
        );
        assert!(frames
            .iter()
            .all(|frame| frame.samples.len() == FRAME_SAMPLES));
    }

    #[test]
    fn passes_16k_input_through_and_pads_the_tail() {
        let mut resampler = FrameResampler::new(16_000, 1).unwrap();
        let frames = resampler.push(&sine(16_000, 1, 200.0, 0.5, 0.0625));
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].samples.len(), FRAME_SAMPLES);
        assert_eq!(resampler.pending_samples(), 360);

        let tail = resampler.flush();
        assert_eq!(tail.len(), 1);
        assert_eq!(tail[0].samples.len(), FRAME_SAMPLES);
        assert!(tail[0].samples[..360].iter().any(|sample| *sample != 0));
        assert!(tail[0].samples[360..].iter().all(|sample| *sample == 0));
        assert!(resampler.flush().is_empty());
    }

    #[test]
    fn downmixes_channels_to_mono() {
        let mut resampler = FrameResampler::new(16_000, 2).unwrap();
        // Left channel +0.5, right channel -0.5 → silence after averaging.
        let input: Vec<f32> = (0..FRAME_SAMPLES).flat_map(|_| [0.5f32, -0.5f32]).collect();
        let frames = resampler.push(&input);
        assert_eq!(frames.len(), 1);
        assert!(frames[0].samples.iter().all(|sample| *sample == 0));
        assert_eq!(frames[0].level, 0.0);
    }

    #[test]
    fn rejects_zero_sample_rate_and_resets_buffers() {
        assert!(FrameResampler::new(0, 1).is_err());
        let mut resampler = FrameResampler::new(16_000, 1).unwrap();
        let _ = resampler.push(&sine(16_000, 1, 200.0, 0.5, 0.01));
        resampler.reset();
        assert_eq!(resampler.pending_samples(), 0);
        assert!(resampler.flush().is_empty());
    }

    #[test]
    fn frame_level_maps_silence_and_loud_signals() {
        assert_eq!(frame_level(&[0i16; FRAME_SAMPLES]), 0.0);
        assert_eq!(frame_level(&[]), 0.0);
        let loud = sine(16_000, 1, 440.0, 1.0, 0.04);
        let samples: Vec<i16> = loud.iter().map(|sample| sample_to_i16(*sample)).collect();
        let level = frame_level(&samples);
        assert!((0.9..=1.0).contains(&level), "full scale sine → {level}");
        let quiet = sine(16_000, 1, 440.0, 0.001, 0.04);
        let samples: Vec<i16> = quiet.iter().map(|sample| sample_to_i16(*sample)).collect();
        assert!(frame_level(&samples) < 0.1);
    }
}

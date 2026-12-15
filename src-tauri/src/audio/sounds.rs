//! Synthesized audio cue sounds (no bundled assets).
//!
//! Every cue is a short sine sweep with a raised-cosine attack/release envelope,
//! rendered for the output device sample rate and played on a background thread.
//! Missing output devices only produce a log warning.

use std::collections::VecDeque;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SizedSample};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundCue {
    /// ~660 → 880 Hz, 90 ms.
    Start,
    /// ~880 → 660 Hz, 90 ms.
    Stop,
    /// ~440 → 330 Hz, 80 ms.
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct CueSpec {
    from_hz: f64,
    to_hz: f64,
    millis: u64,
    gain: f32,
}

impl SoundCue {
    fn spec(self) -> CueSpec {
        match self {
            Self::Start => CueSpec {
                from_hz: 660.0,
                to_hz: 880.0,
                millis: 90,
                gain: 0.22,
            },
            Self::Stop => CueSpec {
                from_hz: 880.0,
                to_hz: 660.0,
                millis: 90,
                gain: 0.22,
            },
            Self::Cancel => CueSpec {
                from_hz: 440.0,
                to_hz: 330.0,
                millis: 80,
                gain: 0.2,
            },
        }
    }

    pub fn duration(self) -> Duration {
        Duration::from_millis(self.spec().millis)
    }
}

/// Samples of silence appended after the cue so the stream keeps running until
/// the cue was fully played.
const TAIL_MILLIS: u64 = 40;

/// Amplitude of sample `frame` of `frames`: raised-cosine attack and release.
fn envelope(frame: usize, frames: usize, ramp: usize) -> f32 {
    let ramp = ramp.max(1);
    let attack = (frame as f32 / ramp as f32).min(1.0);
    let release = ((frames - 1 - frame) as f32 / ramp as f32).min(1.0);
    let smooth = |value: f32| 0.5 * (1.0 - (std::f32::consts::PI * value).cos());
    (smooth(attack) * smooth(release)).clamp(0.0, 1.0)
}

/// Renders the cue as mono `f32` samples at `sample_rate`.
pub fn render_cue(cue: SoundCue, sample_rate: u32) -> Vec<f32> {
    if sample_rate == 0 {
        return Vec::new();
    }
    let spec = cue.spec();
    let frames = (u64::from(sample_rate) * spec.millis / 1000) as usize;
    let ramp = (frames / 5).max(1);
    let mut out = Vec::with_capacity(frames);
    let mut phase = 0.0f64;
    for frame in 0..frames {
        let progress = frame as f64 / frames.max(1) as f64;
        let hz = spec.from_hz + (spec.to_hz - spec.from_hz) * progress;
        phase += 2.0 * std::f64::consts::PI * hz / f64::from(sample_rate);
        out.push(phase.sin() as f32 * spec.gain * envelope(frame, frames, ramp));
    }
    out
}

/// Plays `cue` on the default output device when `enabled` is true. Failures are
/// reported as log warnings only.
pub fn play_cue(cue: SoundCue, enabled: bool) {
    if !enabled {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("vd-cue-sound".to_string())
        .spawn(move || play_on_default_output(cue));
    if let Err(err) = spawned {
        tracing::warn!(error = %err, "Failed to start the cue sound thread");
    }
}

/// Opens the output stream for one sample format. `samples` holds interleaved
/// frames that the device callback consumes in order (silence once exhausted).
fn open_output_stream<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    samples: Vec<f32>,
) -> Result<cpal::Stream, cpal::Error>
where
    T: SizedSample + FromSample<f32>,
{
    let mut queue: VecDeque<f32> = samples.into();
    device.build_output_stream(
        config,
        move |data: &mut [T], _info: &cpal::OutputCallbackInfo| {
            for slot in data.iter_mut() {
                *slot = T::from_sample(queue.pop_front().unwrap_or(0.0));
            }
        },
        |err| tracing::warn!(error = %err, "Output stream error while playing a cue sound"),
        None,
    )
}

fn play_on_default_output(cue: SoundCue) {
    let host = cpal::default_host();
    let Some(device) = host.default_output_device() else {
        tracing::warn!("No output device available; the cue sound was skipped");
        return;
    };
    let config = match device.default_output_config() {
        Ok(config) => config,
        Err(err) => {
            tracing::warn!(error = %err, "Cannot open the output device; the cue sound was skipped");
            return;
        }
    };
    let sample_rate = config.sample_rate();
    let channels = usize::from(config.channels().max(1));
    let tone = render_cue(cue, sample_rate);
    let tail = (u64::from(sample_rate) * TAIL_MILLIS / 1000) as usize;
    let total_frames = tone.len() + tail;
    // Interleave the mono cue for every output channel, then append silence so the
    // stream keeps running until the cue was played completely.
    let mut samples = Vec::with_capacity(total_frames * channels);
    for sample in tone {
        let sample = sample.clamp(-1.0, 1.0);
        for _ in 0..channels {
            samples.push(sample);
        }
    }
    samples.resize(total_frames * channels, 0.0);
    let stream_config = config.config();
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => open_output_stream::<f32>(&device, stream_config, samples),
        cpal::SampleFormat::F64 => open_output_stream::<f64>(&device, stream_config, samples),
        cpal::SampleFormat::I16 => open_output_stream::<i16>(&device, stream_config, samples),
        cpal::SampleFormat::I32 => open_output_stream::<i32>(&device, stream_config, samples),
        cpal::SampleFormat::I8 => open_output_stream::<i8>(&device, stream_config, samples),
        cpal::SampleFormat::U16 => open_output_stream::<u16>(&device, stream_config, samples),
        cpal::SampleFormat::U8 => open_output_stream::<u8>(&device, stream_config, samples),
        other => {
            tracing::warn!(
                ?other,
                "Unsupported output sample format; the cue sound was skipped"
            );
            return;
        }
    };
    let stream = match stream {
        Ok(stream) => stream,
        Err(err) => {
            tracing::warn!(error = %err, "Failed to open the output stream; the cue sound was skipped");
            return;
        }
    };
    if let Err(err) = stream.play() {
        tracing::warn!(error = %err, "Failed to start the output stream; the cue sound was skipped");
        return;
    }
    let play_time =
        Duration::from_millis(total_frames as u64 * 1000 / u64::from(sample_rate.max(1)) + 250);
    std::thread::sleep(play_time);
    drop(stream);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zero_crossings(samples: &[f32]) -> usize {
        samples
            .windows(2)
            .filter(|pair| (pair[0] < 0.0) != (pair[1] < 0.0))
            .count()
    }

    #[test]
    fn renders_the_expected_frame_counts() {
        assert_eq!(render_cue(SoundCue::Start, 48_000).len(), 4320);
        assert_eq!(render_cue(SoundCue::Stop, 44_100).len(), 3969);
        assert_eq!(render_cue(SoundCue::Cancel, 16_000).len(), 1280);
        assert!(render_cue(SoundCue::Start, 0).is_empty());
        assert_eq!(SoundCue::Start.duration(), Duration::from_millis(90));
        assert_eq!(SoundCue::Cancel.duration(), Duration::from_millis(80));
    }

    #[test]
    fn cues_start_and_end_silent_and_stay_below_full_scale() {
        for cue in [SoundCue::Start, SoundCue::Stop, SoundCue::Cancel] {
            let samples = render_cue(cue, 48_000);
            assert_eq!(samples.first().copied(), Some(0.0));
            assert!(
                samples.last().copied().unwrap_or(1.0).abs() < 1e-3,
                "{cue:?}"
            );
            let peak = samples
                .iter()
                .fold(0.0f32, |max, sample| max.max(sample.abs()));
            let gain = cue.spec().gain;
            assert!(
                (gain * 0.8..=gain * 1.05).contains(&peak),
                "{cue:?} peak {peak} should be near {gain}"
            );
            assert!(peak < 0.5, "cues must stay soft");
        }
    }

    #[test]
    fn start_cue_rises_and_stop_cancel_cues_fall() {
        let rising = render_cue(SoundCue::Start, 48_000);
        let (first, second) = rising.split_at(rising.len() / 2);
        assert!(zero_crossings(second) > zero_crossings(first));

        let falling = render_cue(SoundCue::Stop, 48_000);
        let (first, second) = falling.split_at(falling.len() / 2);
        assert!(zero_crossings(second) < zero_crossings(first));

        let cancel = render_cue(SoundCue::Cancel, 48_000);
        let (first, second) = cancel.split_at(cancel.len() / 2);
        assert!(zero_crossings(second) < zero_crossings(first));
    }

    #[test]
    fn envelope_is_bounded() {
        assert_eq!(envelope(0, 100, 20), 0.0);
        assert_eq!(envelope(99, 100, 20), 0.0);
        assert!((0.99..=1.0).contains(&envelope(50, 100, 20)));
        for frame in 0..10 {
            let value = envelope(frame, 10, 1);
            assert!((0.0..=1.0).contains(&value));
        }
    }
}

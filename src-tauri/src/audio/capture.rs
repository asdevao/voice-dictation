//! Microphone capture engine.
//!
//! Three cooperating parts:
//! - the cpal WASAPI callback thread writes raw interleaved `f32` samples into a
//!   lock-free single-producer ring (no allocation, no blocking);
//! - a dedicated control thread owns the `cpal::Stream` and rebuilds it when the
//!   device becomes unavailable (`ErrorKind::DeviceNotAvailable`,
//!   `StreamInvalidated`, `DeviceChanged`);
//! - a worker thread downmixes and resamples to 16 kHz mono `i16` 40 ms frames,
//!   optionally writes a WAV file (16 kHz mono 16-bit PCM), and forwards frames
//!   through a bounded channel.
//!
//! All callbacks are lightweight: the WASAPI callback only stores atomic words.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample};
use hound::{SampleFormat as WavSampleFormat, WavSpec, WavWriter};
use tokio::sync::mpsc;
use tokio::sync::mpsc::error::TryRecvError;

use crate::audio::devices::{self, DeviceError};
use crate::audio::resampler::{FrameResampler, PcmFrame, TARGET_SAMPLE_RATE};
use crate::types::{MicTestState, MicTestUpdatePayload};

/// Duration of one capture frame (40 ms at 16 kHz).
pub const FRAME_MILLIS: u64 = 40;
/// Capacity of the frame channel (10 s of audio between worker and consumer).
pub const EVENT_CAPACITY: usize = 256;
const READY_TIMEOUT: Duration = Duration::from_secs(5);
const CONTROL_TICK: Duration = Duration::from_millis(50);
const WORKER_TICK: Duration = Duration::from_millis(20);
const REBUILD_BACKOFF_MS: u64 = 300;
const MAX_REBUILDS: u32 = 20;
const SLEEP_TICK: Duration = Duration::from_millis(50);

/// Native format of the audio input stream.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AudioFormat {
    pub sample_rate: u32,
    pub channels: u16,
}

/// WAV file outcome reported when the capture stopped.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StoppedInfo {
    /// Path of the WAV file when it was written without errors.
    pub wav_path: Option<PathBuf>,
    pub wav_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CaptureEvent {
    Frame(PcmFrame),
    /// The input stream was rebuilt; the native format may have changed.
    StreamRebuilt {
        sample_rate: u32,
        channels: u16,
    },
    Failed {
        code: String,
        message: String,
    },
    Stopped {
        wav_path: Option<PathBuf>,
        wav_error: Option<String>,
    },
}

#[derive(Debug, Clone, Default)]
pub struct CaptureParams {
    /// Stable device id; `None` uses the system default input device.
    pub device_id: Option<String>,
    /// Optional destination for the 16 kHz mono 16-bit WAV recording.
    pub wav_path: Option<PathBuf>,
}

/* -------------------------------------------------------------------------- */
/* Lock-free ring written by the audio callback                               */
/* -------------------------------------------------------------------------- */

struct PcmRing {
    mask: usize,
    slots: Box<[AtomicU32]>,
    /// Total samples written by the producer (monotonic).
    written: AtomicUsize,
}

impl PcmRing {
    /// `capacity_samples` is rounded up to a power of two.
    fn new(capacity_samples: usize) -> Self {
        let mut size = 1024usize;
        while size < capacity_samples {
            size <<= 1;
        }
        let slots = (0..size).map(|_| AtomicU32::new(0)).collect();
        Self {
            mask: size - 1,
            slots,
            written: AtomicUsize::new(0),
        }
    }

    #[inline]
    fn push_samples(&self, samples: &[f32]) {
        if samples.is_empty() {
            return;
        }
        let mut index = self.written.load(Ordering::Relaxed);
        for sample in samples {
            self.slots[index & self.mask].store(sample.to_bits(), Ordering::Relaxed);
            index += 1;
        }
        self.written.store(index, Ordering::Release);
    }

    /// Copies everything after `read_pos` into `out`, skipping samples that were
    /// overwritten in the meantime. Returns the number of skipped samples.
    fn pull(&self, read_pos: &mut usize, out: &mut Vec<f32>) -> u64 {
        let written = self.written.load(Ordering::Acquire);
        let capacity = self.slots.len();
        let mut pos = *read_pos;
        let mut dropped = 0u64;
        if pos + capacity < written {
            dropped = (written - capacity - pos) as u64;
            pos = written - capacity;
        }
        out.reserve(written.saturating_sub(pos));
        while pos < written {
            let bits = self.slots[pos & self.mask].load(Ordering::Acquire);
            out.push(f32::from_bits(bits));
            pos += 1;
        }
        *read_pos = pos;
        dropped
    }
}

#[derive(Default)]
struct StreamControl {
    /// Set by the cpal error callback to request a stream rebuild.
    rebuild: AtomicBool,
}

/* -------------------------------------------------------------------------- */
/* Stream construction                                                        */
/* -------------------------------------------------------------------------- */

fn handle_stream_error(err: cpal::Error, control: &StreamControl) {
    match err.kind() {
        cpal::ErrorKind::DeviceNotAvailable
        | cpal::ErrorKind::DeviceChanged
        | cpal::ErrorKind::StreamInvalidated => {
            tracing::warn!(kind = ?err.kind(), "Audio input stream was lost; it will be rebuilt");
            control.rebuild.store(true, Ordering::Release);
        }
        cpal::ErrorKind::Xrun => {}
        other => {
            tracing::warn!(kind = ?other, "Audio input stream reported an error");
        }
    }
}

fn build_stream_for_format<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    ring: Arc<PcmRing>,
    control: Arc<StreamControl>,
) -> Result<cpal::Stream, cpal::Error>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let error_control = Arc::clone(&control);
    let stream = device.build_input_stream(
        config,
        move |data: &[T], _info: &cpal::InputCallbackInfo| {
            let mut chunk = [0f32; 256];
            for block in data.chunks(chunk.len()) {
                for (slot, sample) in chunk.iter_mut().zip(block) {
                    *slot = f32::from_sample(*sample);
                }
                ring.push_samples(&chunk[..block.len()]);
            }
        },
        move |err: cpal::Error| handle_stream_error(err, &error_control),
        None,
    )?;
    stream.play()?;
    Ok(stream)
}

fn build_input_stream(
    device: &cpal::Device,
    config: &cpal::SupportedStreamConfig,
    ring: Arc<PcmRing>,
    control: Arc<StreamControl>,
) -> Result<cpal::Stream, cpal::Error> {
    let stream_config = config.config();
    match config.sample_format() {
        SampleFormat::F32 => build_stream_for_format::<f32>(device, stream_config, ring, control),
        SampleFormat::I16 => build_stream_for_format::<i16>(device, stream_config, ring, control),
        SampleFormat::F64 => build_stream_for_format::<f64>(device, stream_config, ring, control),
        SampleFormat::I32 => build_stream_for_format::<i32>(device, stream_config, ring, control),
        SampleFormat::U16 => build_stream_for_format::<u16>(device, stream_config, ring, control),
        SampleFormat::U32 => build_stream_for_format::<u32>(device, stream_config, ring, control),
        SampleFormat::I8 => build_stream_for_format::<i8>(device, stream_config, ring, control),
        SampleFormat::U8 => build_stream_for_format::<u8>(device, stream_config, ring, control),
        other => {
            tracing::warn!(?other, "Unsupported input sample format");
            Err(cpal::Error::new(cpal::ErrorKind::UnsupportedConfig))
        }
    }
}

/* -------------------------------------------------------------------------- */
/* Shared state between the three threads                                     */
/* -------------------------------------------------------------------------- */

struct LiveSource {
    ring: Arc<PcmRing>,
    format: AudioFormat,
    generation: u64,
}

#[derive(Default)]
struct SharedCapture {
    source: Mutex<Option<LiveSource>>,
    closed: AtomicBool,
    failure: Mutex<Option<DeviceError>>,
}

impl SharedCapture {
    fn publish(&self, ring: Arc<PcmRing>, format: AudioFormat) {
        let mut guard = self
            .source
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let generation = guard.as_ref().map_or(0, |live| live.generation + 1);
        *guard = Some(LiveSource {
            ring,
            format,
            generation,
        });
    }

    fn current(&self) -> Option<(Arc<PcmRing>, AudioFormat, u64)> {
        let guard = self
            .source
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard
            .as_ref()
            .map(|live| (Arc::clone(&live.ring), live.format, live.generation))
    }

    fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    /// Marks the capture as finished; `failure` is set before `closed`.
    fn close(&self, failure: Option<DeviceError>) {
        if let Some(failure) = failure.clone() {
            *self
                .failure
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(failure);
        }
        self.closed.store(true, Ordering::Release);
    }

    fn take_failure(&self) -> Option<DeviceError> {
        self.failure
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
    }
}

fn spawn_thread(name: &str, run: impl FnOnce() + Send + 'static) -> Result<(), DeviceError> {
    std::thread::Builder::new()
        .name(name.to_string())
        .spawn(run)
        .map(|_| ())
        .map_err(|err| {
            DeviceError::Unavailable(format!("Failed to start the {name} thread: {err}"))
        })
}

fn sleep_unless_stopped(stop: &AtomicBool, total: Duration) {
    let deadline = Instant::now() + total;
    while Instant::now() < deadline {
        if stop.load(Ordering::Acquire) {
            return;
        }
        std::thread::sleep(SLEEP_TICK.min(deadline.saturating_duration_since(Instant::now())));
    }
}

fn resolve_for_attempt(
    device_id: Option<&str>,
    first_attempt: bool,
) -> Result<devices::ResolvedInputDevice, DeviceError> {
    match devices::resolve_input_device(device_id) {
        Ok(resolved) => Ok(resolved),
        Err(DeviceError::NotFound(id)) if !first_attempt => {
            tracing::warn!(device_id = %id, "The selected microphone disappeared; falling back to the default device");
            devices::resolve_input_device(None)
        }
        Err(err) => Err(err),
    }
}

/// Blocks until stop is requested or the stream must be rebuilt. Returns `true`
/// when a rebuild was requested.
fn watch_stream(stop: &AtomicBool, control: &StreamControl) -> bool {
    let tick = crossbeam_channel::tick(CONTROL_TICK);
    loop {
        crossbeam_channel::select! {
            recv(tick) -> _ => {}
        }
        if stop.load(Ordering::Acquire) {
            return false;
        }
        if control.rebuild.swap(false, Ordering::AcqRel) {
            return true;
        }
    }
}

/// Owns the `cpal::Stream` for the whole capture and rebuilds it after device
/// loss.
fn control_main(
    shared: Arc<SharedCapture>,
    device_id: Option<String>,
    ready: SyncSender<Result<AudioFormat, DeviceError>>,
    stop: Arc<AtomicBool>,
) {
    let mut ready = Some(ready);
    let mut first_attempt = true;
    let mut rebuilds = 0u32;
    let failure: Option<DeviceError> = loop {
        let is_first_attempt = first_attempt;
        if first_attempt {
            first_attempt = false;
        } else {
            sleep_unless_stopped(&stop, Duration::from_millis(REBUILD_BACKOFF_MS));
            if stop.load(Ordering::Acquire) {
                break None;
            }
            rebuilds += 1;
            if rebuilds > MAX_REBUILDS {
                tracing::error!("Giving up on the microphone after too many stream rebuilds");
                break Some(DeviceError::Unavailable(
                    "Microphone stream was lost repeatedly".to_string(),
                ));
            }
        }
        let resolved = match resolve_for_attempt(device_id.as_deref(), is_first_attempt) {
            Ok(resolved) => resolved,
            Err(err) => break Some(err),
        };
        let config = match resolved.device.default_input_config() {
            Ok(config) => config,
            Err(err) => break Some(DeviceError::from_cpal(err)),
        };
        let format = AudioFormat {
            sample_rate: config.sample_rate(),
            channels: config.channels(),
        };
        let ring = Arc::new(PcmRing::new(
            format.sample_rate as usize * format.channels.max(1) as usize,
        ));
        let control = Arc::new(StreamControl::default());
        let stream = match build_input_stream(
            &resolved.device,
            &config,
            Arc::clone(&ring),
            Arc::clone(&control),
        ) {
            Ok(stream) => stream,
            Err(err) => break Some(DeviceError::from_cpal(err)),
        };
        shared.publish(Arc::clone(&ring), format);
        if let Some(ready) = ready.take() {
            let _ = ready.send(Ok(format));
        }
        tracing::info!(
            device = %resolved.name,
            sample_rate = format.sample_rate,
            channels = format.channels,
            "Microphone capture started"
        );
        let lost = watch_stream(&stop, &control);
        drop(stream);
        if !lost {
            break None;
        }
        tracing::warn!("Audio input stream was lost; rebuilding it");
    };
    if let (Some(ready), Some(err)) = (ready.take(), failure.as_ref()) {
        let _ = ready.send(Err(err.clone()));
    }
    shared.close(failure);
}

fn open_wav(path: &Path) -> Result<WavWriter<std::io::BufWriter<std::fs::File>>, String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    WavWriter::create(
        path,
        WavSpec {
            channels: 1,
            sample_rate: TARGET_SAMPLE_RATE,
            bits_per_sample: 16,
            sample_format: WavSampleFormat::Int,
        },
    )
    .map_err(|err| err.to_string())
}

type WavState = Option<WavWriter<std::io::BufWriter<std::fs::File>>>;

fn write_frame_to_wav(wav: &mut WavState, wav_error: &mut Option<String>, frame: &PcmFrame) {
    let Some(writer) = wav.as_mut() else {
        return;
    };
    for sample in &frame.samples {
        if let Err(err) = writer.write_sample(*sample) {
            tracing::warn!(error = %err, "Failed to write the session audio file");
            *wav_error = Some(err.to_string());
            *wav = None;
            return;
        }
    }
}

fn finish_wav(
    mut wav: WavState,
    wav_error: Option<String>,
    requested_path: Option<&Path>,
) -> StoppedInfo {
    let mut error = wav_error;
    if let Some(writer) = wav.take() {
        if let Err(err) = writer.finalize() {
            error = Some(err.to_string());
        }
    }
    match error {
        Some(wav_error) => StoppedInfo {
            wav_path: None,
            wav_error: Some(wav_error),
        },
        None => StoppedInfo {
            wav_path: requested_path.map(Path::to_path_buf),
            wav_error: None,
        },
    }
}

/// Reads the ring, resamples to 16 kHz frames, writes the WAV file and forwards
/// frames until the control thread closes the capture.
fn worker_main(
    shared: Arc<SharedCapture>,
    events: mpsc::Sender<CaptureEvent>,
    wav_path: Option<PathBuf>,
    stop: Arc<AtomicBool>,
) {
    let mut wav: WavState = None;
    let mut wav_error: Option<String> = None;
    if let Some(path) = wav_path.as_deref() {
        match open_wav(path) {
            Ok(writer) => wav = Some(writer),
            Err(err) => {
                tracing::warn!(error = %err, path = %path.display(), "Cannot create the session audio file; audio will not be saved");
                wav_error = Some(err);
            }
        }
    }
    let mut resampler: Option<FrameResampler> = None;
    let mut ring: Option<Arc<PcmRing>> = None;
    let mut read_pos = 0usize;
    let mut generation: Option<u64> = None;
    let mut last_overflow_warning = Instant::now()
        .checked_sub(Duration::from_secs(10))
        .unwrap_or_else(Instant::now);
    let tick = crossbeam_channel::tick(WORKER_TICK);
    let mut raw = Vec::<f32>::with_capacity(16 * 1024);
    loop {
        crossbeam_channel::select! {
            recv(tick) -> _ => {}
        }
        if let Some((new_ring, format, live_generation)) = shared.current() {
            if generation != Some(live_generation) {
                generation = Some(live_generation);
                read_pos = 0;
                ring = Some(new_ring);
                resampler = match FrameResampler::new(format.sample_rate, format.channels) {
                    Ok(resampler) => Some(resampler),
                    Err(message) => {
                        tracing::error!(%message, "Cannot build the resampler; stopping the capture");
                        stop.store(true, Ordering::Release);
                        let _ = events.blocking_send(CaptureEvent::Failed {
                            code: "resamplerError".to_string(),
                            message,
                        });
                        return;
                    }
                };
                if live_generation > 0
                    && events
                        .blocking_send(CaptureEvent::StreamRebuilt {
                            sample_rate: format.sample_rate,
                            channels: format.channels,
                        })
                        .is_err()
                {
                    return;
                }
            }
        }
        raw.clear();
        let mut dropped = 0u64;
        if let (Some(ring), Some(resampler)) = (ring.as_ref(), resampler.as_mut()) {
            dropped = ring.pull(&mut read_pos, &mut raw);
            for frame in resampler.push(&raw) {
                write_frame_to_wav(&mut wav, &mut wav_error, &frame);
                if events.blocking_send(CaptureEvent::Frame(frame)).is_err() {
                    stop.store(true, Ordering::Release);
                    return;
                }
            }
        }
        if dropped > 0 && last_overflow_warning.elapsed() >= Duration::from_secs(10) {
            last_overflow_warning = Instant::now();
            tracing::warn!(
                dropped,
                "Audio capture buffer overflowed; some samples were skipped"
            );
        }
        if shared.is_closed() {
            if let Some(resampler) = resampler.as_mut() {
                for frame in resampler.flush() {
                    write_frame_to_wav(&mut wav, &mut wav_error, &frame);
                    if events.blocking_send(CaptureEvent::Frame(frame)).is_err() {
                        return;
                    }
                }
            }
            let stopped = finish_wav(wav.take(), wav_error.take(), wav_path.as_deref());
            if let Some(failure) = shared.take_failure() {
                let _ = events.blocking_send(CaptureEvent::Failed {
                    code: failure.code().to_string(),
                    message: failure.to_string(),
                });
            }
            let _ = events.blocking_send(CaptureEvent::Stopped {
                wav_path: stopped.wav_path,
                wav_error: stopped.wav_error,
            });
            return;
        }
    }
}

/* -------------------------------------------------------------------------- */
/* Public API                                                                 */
/* -------------------------------------------------------------------------- */

pub struct CaptureHandle {
    pub format: AudioFormat,
    events: mpsc::Receiver<CaptureEvent>,
    stop: Arc<AtomicBool>,
}

impl CaptureHandle {
    pub fn events(&mut self) -> &mut mpsc::Receiver<CaptureEvent> {
        &mut self.events
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Release);
    }
}

impl Drop for CaptureHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Starts the control and worker threads and waits until the input stream is
/// open (or failed).
pub fn start_capture(params: CaptureParams) -> Result<CaptureHandle, DeviceError> {
    let (events_tx, events_rx) = mpsc::channel::<CaptureEvent>(EVENT_CAPACITY);
    let stop = Arc::new(AtomicBool::new(false));
    let shared = Arc::new(SharedCapture::default());
    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<Result<AudioFormat, DeviceError>>(1);

    {
        let shared = Arc::clone(&shared);
        let stop = Arc::clone(&stop);
        spawn_thread("vd-audio-worker", move || {
            worker_main(shared, events_tx, params.wav_path.clone(), stop);
        })?;
    }
    {
        let shared = Arc::clone(&shared);
        let stop = Arc::clone(&stop);
        spawn_thread("vd-audio-control", move || {
            control_main(shared, params.device_id.clone(), ready_tx, stop);
        })?;
    }

    match ready_rx.recv_timeout(READY_TIMEOUT) {
        Ok(Ok(format)) => Ok(CaptureHandle {
            format,
            events: events_rx,
            stop,
        }),
        Ok(Err(err)) => Err(err),
        Err(_) => {
            stop.store(true, Ordering::Release);
            shared.close(None);
            Err(DeviceError::Unavailable(
                "Timed out while opening the microphone".to_string(),
            ))
        }
    }
}

/// Result of a short level measurement.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LevelProbe {
    pub peak_level: f32,
    pub frames: usize,
    pub format: AudioFormat,
}

fn frame_event_to_probe(event: CaptureEvent, probe: &mut LevelProbe) -> bool {
    match event {
        CaptureEvent::Frame(frame) => {
            probe.peak_level = probe.peak_level.max(frame.level);
            probe.frames += 1;
            true
        }
        CaptureEvent::StreamRebuilt { .. } => true,
        CaptureEvent::Failed { .. } | CaptureEvent::Stopped { .. } => false,
    }
}

fn probe_tick_sleep(deadline: Instant) -> bool {
    if Instant::now() >= deadline {
        return false;
    }
    std::thread::sleep(Duration::from_millis(5).min(deadline - Instant::now()));
    true
}

/// Opens the microphone for `duration` and reports the peak level. Blocking;
/// run inside `spawn_blocking` from async code.
pub fn probe_level(device_id: Option<&str>, duration: Duration) -> Result<LevelProbe, DeviceError> {
    let mut capture = start_capture(CaptureParams {
        device_id: device_id.map(str::to_string),
        wav_path: None,
    })?;
    let deadline = Instant::now() + duration;
    let mut probe = LevelProbe {
        peak_level: 0.0,
        frames: 0,
        format: capture.format,
    };
    loop {
        match capture.events().try_recv() {
            Ok(event) => {
                if !frame_event_to_probe(event, &mut probe) {
                    break;
                }
            }
            Err(TryRecvError::Disconnected) => break,
            Err(TryRecvError::Empty) => {
                if !probe_tick_sleep(deadline) {
                    break;
                }
            }
        }
    }
    capture.stop();
    let shutdown_deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match capture.events().try_recv() {
            Ok(CaptureEvent::Stopped { .. }) | Err(TryRecvError::Disconnected) => break,
            Ok(CaptureEvent::Failed { code, message }) => {
                return Err(match code.as_str() {
                    "notFound" => DeviceError::NotFound(message),
                    _ => DeviceError::Unavailable(message),
                });
            }
            Ok(_) => {}
            Err(TryRecvError::Empty) => {
                if !probe_tick_sleep(shutdown_deadline) {
                    break;
                }
            }
        }
    }
    Ok(probe)
}

/// Waits (async) for the capture to report `Stopped` after `CaptureHandle::stop`
/// was called. Returns `None` on timeout or when the channel closed first.
pub async fn drain_capture(
    events: &mut mpsc::Receiver<CaptureEvent>,
    limit: Duration,
) -> Option<StoppedInfo> {
    let deadline = tokio::time::Instant::now() + limit;
    loop {
        match tokio::time::timeout_at(deadline, events.recv()).await {
            Ok(Some(CaptureEvent::Stopped {
                wav_path,
                wav_error,
            })) => {
                return Some(StoppedInfo {
                    wav_path,
                    wav_error,
                });
            }
            Ok(Some(_)) => {}
            Ok(None) | Err(_) => return None,
        }
    }
}

/* -------------------------------------------------------------------------- */
/* Microphone test (settings page "试音")                                      */
/* -------------------------------------------------------------------------- */

/// Longest duration of a microphone test.
pub const MIC_TEST_MAX_MS: u64 = 10_000;
/// Name of the temporary recording of a microphone test, in the audio
/// directory; every test overwrites the previous file.
pub const MIC_TEST_WAV_FILE: &str = "mic-test.wav";
/// A test without any voice so far ends with `noSignal`.
const MIC_TEST_NO_VOICE_MS: u64 = 6_000;
/// A test that heard voice ends after this much trailing silence.
const MIC_TEST_TRAILING_SILENCE_MS: u64 = 1_500;
const MIC_TEST_TICK: Duration = Duration::from_millis(20);
const MIC_TEST_EMIT_INTERVAL: Duration = Duration::from_millis(50);
/// Level above which a frame counts as voice: RMS 0.008 (about −42 dBFS), the
/// voice threshold measured in the original guide. The first version used 0.05
/// (−57 dBFS). That is below the noise floor of an ordinary notebook microphone
/// (about −52 dBFS on the test machine), so silence counted as voice, the test
/// ended as soon as it started and its playback held nothing but noise.
const MIC_TEST_VOICE_LEVEL: f32 = 0.30;

/// Emits `mic-test:update` payloads (wired to the Tauri event system).
pub type MicTestEmitter = Arc<dyn Fn(MicTestUpdatePayload) + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MicTestDecision {
    Continue,
    Finish(MicTestState),
}

/// Tracks whether and when the microphone heard voice.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VoiceTracker {
    pub ever_voice: bool,
    /// Elapsed time (ms) of the last frame that carried voice.
    pub last_voice_ms: Option<u64>,
}

impl VoiceTracker {
    /// Records a frame level; returns `true` when the frame counts as voice.
    pub fn observe(&mut self, elapsed_ms: u64, level: f32) -> bool {
        if level >= MIC_TEST_VOICE_LEVEL {
            self.ever_voice = true;
            self.last_voice_ms = Some(elapsed_ms);
            true
        } else {
            false
        }
    }
}

fn decide_mic_test(
    elapsed_ms: u64,
    tracker: &VoiceTracker,
    cancel_requested: bool,
) -> MicTestDecision {
    if cancel_requested {
        return MicTestDecision::Finish(if tracker.ever_voice {
            MicTestState::Done
        } else {
            MicTestState::NoSignal
        });
    }
    if !tracker.ever_voice && elapsed_ms >= MIC_TEST_NO_VOICE_MS {
        return MicTestDecision::Finish(MicTestState::NoSignal);
    }
    if let Some(last_voice_ms) = tracker.last_voice_ms {
        if elapsed_ms.saturating_sub(last_voice_ms) >= MIC_TEST_TRAILING_SILENCE_MS {
            return MicTestDecision::Finish(MicTestState::Done);
        }
    }
    if elapsed_ms >= MIC_TEST_MAX_MS {
        return MicTestDecision::Finish(if tracker.ever_voice {
            MicTestState::Done
        } else {
            MicTestState::NoSignal
        });
    }
    MicTestDecision::Continue
}

struct ActiveMicTest {
    id: u64,
    cancel: Arc<AtomicBool>,
}

/// Ensures only one microphone test runs at a time and owns its cancellation.
#[derive(Default)]
pub struct MicTestController {
    active: Mutex<Option<ActiveMicTest>>,
}

static MIC_TEST_NEXT_ID: AtomicU64 = AtomicU64::new(1);

impl MicTestController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_running(&self) -> bool {
        self.active
            .lock()
            .map(|guard| guard.is_some())
            .unwrap_or(false)
    }

    /// Starts a microphone test on the background runtime. `wav_path` is
    /// overwritten by every test.
    pub fn start(
        self: &Arc<Self>,
        emit: MicTestEmitter,
        device_id: Option<String>,
        wav_path: PathBuf,
    ) -> Result<(), String> {
        let mut guard = self
            .active
            .lock()
            .map_err(|_| "Microphone test state lock poisoned".to_string())?;
        if guard.is_some() {
            return Err("A microphone test is already running".to_string());
        }
        let id = MIC_TEST_NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let cancel = Arc::new(AtomicBool::new(false));
        *guard = Some(ActiveMicTest {
            id,
            cancel: Arc::clone(&cancel),
        });
        drop(guard);
        let controller = Arc::clone(self);
        tauri::async_runtime::spawn(async move {
            run_mic_test(&controller, id, emit, device_id, wav_path, cancel).await;
        });
        Ok(())
    }

    /// Requests cancellation of the running test. Returns `false` when none runs.
    pub fn stop(&self) -> bool {
        self.active
            .lock()
            .ok()
            .and_then(|guard| {
                guard
                    .as_ref()
                    .map(|active| active.cancel.store(true, Ordering::Release))
            })
            .is_some()
    }

    fn finish(&self, id: u64) {
        if let Ok(mut guard) = self.active.lock() {
            if guard.as_ref().is_some_and(|active| active.id == id) {
                *guard = None;
            }
        }
    }
}

/// Runs one microphone test: captures (max 10 s), emits progress at ~20 Hz and
/// ends with `done`, `noSignal` or `error`.
async fn run_mic_test(
    controller: &Arc<MicTestController>,
    id: u64,
    emit: MicTestEmitter,
    device_id: Option<String>,
    wav_path: PathBuf,
    cancel: Arc<AtomicBool>,
) {
    let started = Instant::now();
    let wav_path_for_task = wav_path.clone();
    let started_capture = tauri::async_runtime::spawn_blocking(move || {
        start_capture(CaptureParams {
            device_id,
            wav_path: Some(wav_path_for_task),
        })
    })
    .await;
    let mut capture = match started_capture {
        Ok(Ok(handle)) => handle,
        outcome => {
            let message = match outcome {
                Ok(Err(err)) => err.to_string(),
                Err(err) => format!("Microphone test task failed: {err}"),
                Ok(Ok(_)) => unreachable!("handled by the arm above"),
            };
            tracing::warn!(%message, "Microphone test could not start");
            emit(MicTestUpdatePayload {
                state: MicTestState::Error,
                level: 0.0,
                elapsed_ms: started.elapsed().as_millis() as u64,
                has_voice: false,
                audio_path: None,
            });
            controller.finish(id);
            return;
        }
    };
    let mut error_message: Option<String> = None;
    let mut tracker = VoiceTracker::default();
    let mut last_level = 0.0f32;
    let mut last_emit = Instant::now()
        .checked_sub(MIC_TEST_EMIT_INTERVAL)
        .unwrap_or_else(Instant::now);
    let final_state = loop {
        let elapsed_ms = started.elapsed().as_millis() as u64;
        match decide_mic_test(elapsed_ms, &tracker, cancel.load(Ordering::Acquire)) {
            MicTestDecision::Finish(state) => break state,
            MicTestDecision::Continue => {}
        }
        tokio::select! {
            _ = tokio::time::sleep(MIC_TEST_TICK) => {}
            event = capture.events().recv() => match event {
                Some(CaptureEvent::Frame(frame)) => {
                    tracker.observe(elapsed_ms, frame.level);
                    last_level = frame.level;
                }
                Some(CaptureEvent::Failed { code, message }) => {
                    error_message = Some(format!("{code}: {message}"));
                    break MicTestState::Error;
                }
                Some(CaptureEvent::StreamRebuilt { .. }) => {}
                Some(CaptureEvent::Stopped { .. }) | None => {
                    // The capture ended on its own: finish with what was heard.
                    break if tracker.ever_voice {
                        MicTestState::Done
                    } else {
                        MicTestState::NoSignal
                    };
                }
            },
        }
        if last_emit.elapsed() >= MIC_TEST_EMIT_INTERVAL {
            last_emit = Instant::now();
            emit(MicTestUpdatePayload {
                state: MicTestState::Recording,
                level: last_level,
                elapsed_ms: started.elapsed().as_millis() as u64,
                has_voice: tracker.ever_voice,
                audio_path: None,
            });
        }
    };
    capture.stop();
    let stopped = drain_capture(capture.events(), Duration::from_secs(2)).await;
    let audio_path = match (&final_state, stopped) {
        (MicTestState::Done, Some(info)) => info.wav_path,
        _ => None,
    }
    .map(|path| path.to_string_lossy().into_owned());
    let elapsed_ms = started.elapsed().as_millis() as u64;
    if let Some(message) = &error_message {
        tracing::warn!(%message, "Microphone test failed");
    }
    emit(MicTestUpdatePayload {
        state: final_state,
        level: last_level,
        elapsed_ms,
        has_voice: tracker.ever_voice,
        audio_path,
    });
    controller.finish(id);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_preserves_order_and_reports_overwrites() {
        let ring = PcmRing::new(8);
        assert_eq!(ring.slots.len(), 1024);
        ring.push_samples(&[1.0, 2.0, 3.0]);
        let mut read_pos = 0;
        let mut out = Vec::new();
        assert_eq!(ring.pull(&mut read_pos, &mut out), 0);
        assert_eq!(out, vec![1.0, 2.0, 3.0]);
        out.clear();
        ring.pull(&mut read_pos, &mut out);
        assert!(out.is_empty(), "nothing new");

        let small = PcmRing::new(4);
        let slots = small.slots.len();
        let burst: Vec<f32> = (0..slots + 10).map(|index| index as f32).collect();
        small.push_samples(&burst);
        let mut read_pos = 0;
        let mut out = Vec::new();
        let dropped = small.pull(&mut read_pos, &mut out);
        assert_eq!(dropped as usize, 10);
        assert_eq!(out.len(), slots);
        assert_eq!(out[0], 10.0);
        assert_eq!(out.last().copied(), Some((slots + 9) as f32));
    }

    #[test]
    fn mic_test_ends_without_signal_after_six_seconds() {
        let tracker = VoiceTracker::default();
        assert_eq!(
            decide_mic_test(5_999, &tracker, false),
            MicTestDecision::Continue
        );
        assert_eq!(
            decide_mic_test(6_000, &tracker, false),
            MicTestDecision::Finish(MicTestState::NoSignal)
        );
    }

    #[test]
    fn mic_test_ends_after_trailing_silence() {
        let mut tracker = VoiceTracker::default();
        assert!(tracker.observe(2_000, 0.3));
        assert!(!tracker.observe(2_100, 0.01));
        assert_eq!(
            decide_mic_test(3_400, &tracker, false),
            MicTestDecision::Continue
        );
        assert_eq!(
            decide_mic_test(3_500, &tracker, false),
            MicTestDecision::Finish(MicTestState::Done)
        );
    }

    #[test]
    fn microphone_noise_floor_is_not_voice() {
        // Level 0.13 is the noise floor of the notebook microphone array the
        // first version was tested with (about −52 dBFS per channel). It must
        // neither start nor keep a test alive.
        const NOISE_FLOOR: f32 = 0.13;
        let mut tracker = VoiceTracker::default();
        assert!(!tracker.observe(0, NOISE_FLOOR));
        assert!(!tracker.observe(2_000, NOISE_FLOOR));
        assert!(!tracker.ever_voice);
        assert_eq!(
            decide_mic_test(MIC_TEST_NO_VOICE_MS, &tracker, false),
            MicTestDecision::Finish(MicTestState::NoSignal)
        );
        // Speech of a normal loudness (about −40 dBFS and above) passes.
        assert!(tracker.observe(2_020, 0.34));
        assert!(tracker.ever_voice);
    }

    #[test]
    fn mic_test_stops_at_ten_seconds_and_on_cancel() {
        let mut tracker = VoiceTracker::default();
        tracker.observe(500, 0.5);
        tracker.observe(9_900, 0.5);
        assert_eq!(
            decide_mic_test(10_000, &tracker, false),
            MicTestDecision::Finish(MicTestState::Done)
        );
        assert_eq!(
            decide_mic_test(1_000, &tracker, true),
            MicTestDecision::Finish(MicTestState::Done)
        );
        assert_eq!(
            decide_mic_test(1_000, &VoiceTracker::default(), true),
            MicTestDecision::Finish(MicTestState::NoSignal)
        );
    }

    #[tokio::test]
    async fn drain_capture_returns_none_on_timeout() {
        let (_tx, mut rx) = mpsc::channel::<CaptureEvent>(4);
        let none = drain_capture(&mut rx, Duration::from_millis(20)).await;
        assert_eq!(none, None);
    }
}

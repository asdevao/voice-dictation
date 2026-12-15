//! Audio subsystem: microphone capture, resampling, device enumeration and
//! cue sounds.

pub mod capture;
pub mod devices;
pub mod resampler;
pub mod sounds;

/// Bytes of one 16 kHz mono s16le 40 ms frame.
pub const FRAME_BYTES: usize = resampler::FRAME_SAMPLES * 2;

pub use capture::{
    drain_capture, probe_level, start_capture, AudioFormat, CaptureEvent, CaptureHandle,
    CaptureParams, MicTestController, MicTestEmitter, StoppedInfo,
};
pub use devices::{check_microphone, list_input_devices, DeviceError};
pub use resampler::TARGET_SAMPLE_RATE;
pub use resampler::{frame_level, FrameResampler, PcmFrame, FRAME_MILLIS, FRAME_SAMPLES};
pub use sounds::{play_cue, SoundCue};

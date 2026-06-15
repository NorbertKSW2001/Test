pub mod activity;
pub mod capture;
pub mod codec;
pub mod debug;
pub mod frame;
pub mod playback_queue;
pub mod smoothing;

pub use activity::{
    analyse_voice_activity,
    VoiceActivityStats,
};

pub use capture::{
    VoiceCaptureError,
    VoiceCaptureRuntime,
    VoiceInputDeviceInfo,
};

pub use codec::{
    apply_gain,
    clamp_sample,
    decode_pcm_f32_le,
    decode_pcm_i16_le,
    encode_pcm_f32_le,
    encode_pcm_i16_le,
    VoicePayloadDecodeError,
};

pub use debug::{
    generate_debug_voice_frame,
    generate_debug_voice_payload,
    generate_debug_voice_tone_frame,
    VoiceCaptureDebugState,
    VoiceDebugFrameReport,
    VoiceOpenMicDebugSummary,
};

pub use frame::{
    frame_sample_count_for_sample_rate,
    VoiceAudioFrame,
    VoiceFrameChunker,
};

pub use smoothing::{
    last_sample,
    smooth_frame_start_from_previous_sample,
    smoothing_ramp_sample_count,
    VoiceSmoothingConfig,
    DEFAULT_VOICE_SMOOTHING_RAMP_MS,
};

pub use playback_queue::VoicePlaybackQueue;

pub const DEFAULT_VOICE_FRAME_MS: u32 = 20;
pub const DEFAULT_VOICE_ACTIVITY_RMS_THRESHOLD: f32 = 0.015;
pub const DEFAULT_VOICE_ACTIVITY_PEAK_THRESHOLD: f32 = 0.050;
pub const DEFAULT_CAPTURE_BUFFER_MAX_SAMPLES: usize = 48_000;
pub const DEFAULT_PLAYBACK_QUEUE_MAX_FRAMES: usize = 128;
pub const DEFAULT_VOICE_SAMPLE_RATE_HZ: u32 = 48_000;
pub const DEFAULT_DEBUG_VOICE_TONE_FREQUENCY_HZ: f32 = 660.0;
pub const DEFAULT_DEBUG_VOICE_TONE_GAIN: f32 = 0.20;

pub fn mix_voice_frames(frames: &[VoiceAudioFrame], sample_rate_hz: u32) -> VoiceAudioFrame {
    let max_len = frames
        .iter()
        .map(|frame| frame.samples.len())
        .max()
        .unwrap_or(0);

    let mut mixed = vec![0.0; max_len];

    for frame in frames {
        for (index, sample) in frame.samples.iter().enumerate() {
            mixed[index] = clamp_sample(mixed[index] + *sample);
        }
    }

    VoiceAudioFrame::new(mixed, sample_rate_hz)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixer_sums_and_clamps_frames() {
        let a = VoiceAudioFrame::new(vec![0.7, 0.2, -0.2], 48_000);
        let b = VoiceAudioFrame::new(vec![0.7, -0.5, -0.9], 48_000);

        let mixed = mix_voice_frames(&[a, b], 48_000);

        assert_eq!(mixed.samples, vec![1.0, -0.3, -1.0]);
    }

    #[test]
    fn mixer_handles_empty_input() {
        let mixed = mix_voice_frames(&[], 48_000);

        assert!(mixed.is_empty());
        assert_eq!(mixed.sample_rate_hz, 48_000);
    }
}
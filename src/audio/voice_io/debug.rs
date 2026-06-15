use super::capture::{
    VoiceCaptureError,
    VoiceCaptureRuntime,
};
use super::codec::{
    clamp_sample,
    decode_pcm_i16_le,
};
use super::frame::frame_sample_count_for_sample_rate;
use super::{
    VoiceActivityStats,
    VoiceAudioFrame,
    DEFAULT_DEBUG_VOICE_TONE_FREQUENCY_HZ,
    DEFAULT_DEBUG_VOICE_TONE_GAIN,
    DEFAULT_VOICE_ACTIVITY_PEAK_THRESHOLD,
    DEFAULT_VOICE_ACTIVITY_RMS_THRESHOLD,
    DEFAULT_VOICE_FRAME_MS,
    DEFAULT_VOICE_SAMPLE_RATE_HZ,
};

#[derive(Debug, Clone, PartialEq)]
pub struct VoiceDebugFrameReport {
    pub frame: VoiceAudioFrame,
    pub activity: VoiceActivityStats,
    pub payload: Vec<u8>,
    pub payload_len: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VoiceOpenMicDebugSummary {
    pub context_label: String,
    pub frame_count: usize,
    pub active_frame_count: usize,
    pub first_active_rms: Option<f32>,
    pub first_active_peak: Option<f32>,
    pub frame_sample_count: Option<usize>,
    pub payload_len: Option<usize>,
}

impl VoiceOpenMicDebugSummary {
    pub fn from_reports(context_label: &str, reports: &[VoiceDebugFrameReport]) -> Option<Self> {
        if reports.is_empty() {
            return None;
        }

        let first_active = reports.iter().find(|report| report.activity.active);

        Some(Self {
            context_label: context_label.to_string(),
            frame_count: reports.len(),
            active_frame_count: reports
                .iter()
                .filter(|report| report.activity.active)
                .count(),
            first_active_rms: first_active.map(|report| report.activity.rms),
            first_active_peak: first_active.map(|report| report.activity.peak),
            frame_sample_count: reports.first().map(|report| report.frame.sample_count()),
            payload_len: reports.first().map(|report| report.payload_len),
        })
    }

    pub fn has_voice_activity(&self) -> bool {
        self.active_frame_count > 0
    }
}

#[derive(Debug, Default)]
pub struct VoiceCaptureDebugState {
    runtime: Option<VoiceCaptureRuntime>,
    capture_enabled: bool,
    device_logged: bool,
    open_mic_started_logged: bool,
}

impl VoiceCaptureDebugState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn capture_enabled(&self) -> bool {
        self.capture_enabled
    }

    pub fn runtime_started(&self) -> bool {
        self.runtime.is_some()
    }

    pub fn ensure_capture_runtime_started(&mut self) -> bool {
        self.ensure_runtime_started();
        self.runtime.is_some()
    }

    pub fn drain_open_mic_frames(&mut self) -> Result<Vec<VoiceDebugFrameReport>, VoiceCaptureError> {
        self.ensure_runtime_started();

        let Some(runtime) = self.runtime.as_mut() else {
            return Ok(Vec::new());
        };

        runtime.drain_debug_frames()
    }

    pub fn update_open_mic_debug(&mut self, context_label: &str) {
        if !self.open_mic_started_logged {
            println!(
                "[VOICE AUDIO] Open mic capture requested for context={}",
                context_label
            );
            self.open_mic_started_logged = true;
        }

        match self.drain_open_mic_frames() {
            Ok(frames) => {
                let Some(summary) = VoiceOpenMicDebugSummary::from_reports(context_label, &frames)
                else {
                    return;
                };

                if summary.has_voice_activity() {
                    println!(
                        "[VOICE AUDIO] Open mic context={} frames={} active={} first_rms={:.4} first_peak={:.4} samples={} payload_bytes={}",
                        summary.context_label,
                        summary.frame_count,
                        summary.active_frame_count,
                        summary.first_active_rms.unwrap_or(0.0),
                        summary.first_active_peak.unwrap_or(0.0),
                        summary.frame_sample_count.unwrap_or(0),
                        summary.payload_len.unwrap_or(0)
                    );
                }
            }
            Err(error) => {
                println!(
                    "[VOICE AUDIO] Failed to drain open mic frames context={}: {}",
                    context_label,
                    error
                );
            }
        }
    }

    pub fn update_f2_debug(&mut self) {
        if macroquad::prelude::is_key_pressed(macroquad::prelude::KeyCode::F2) {
            self.capture_enabled = !self.capture_enabled;

            if self.capture_enabled {
                println!("[VOICE AUDIO] F2 voice capture debug enabled");
                self.ensure_runtime_started();
            } else {
                println!("[VOICE AUDIO] F2 voice capture debug disabled");
            }
        }

        if !self.capture_enabled {
            return;
        }

        self.ensure_runtime_started();

        let Some(runtime) = self.runtime.as_mut() else {
            return;
        };

        match runtime.drain_debug_frames() {
            Ok(frames) => {
                for report in frames {
                    if report.activity.active {
                        println!(
                            "[VOICE AUDIO] Voice activity detected rms={:.4} peak={:.4} samples={} payload_bytes={} packet_ready={}",
                            report.activity.rms,
                            report.activity.peak,
                            report.frame.sample_count(),
                            report.payload_len,
                            !report.payload.is_empty()
                        );
                    }
                }
            }
            Err(error) => {
                println!("[VOICE AUDIO] Failed to drain capture frames: {}", error);
            }
        }
    }

    fn ensure_runtime_started(&mut self) {
        if self.runtime.is_some() {
            return;
        }

        match VoiceCaptureRuntime::start_default_input() {
            Ok(runtime) => {
                let info = runtime.device_info().clone();

                println!(
                    "[VOICE AUDIO] Default input device detected: '{}' sample_rate={}Hz channels={} format={}",
                    info.name,
                    info.sample_rate_hz,
                    info.channels,
                    info.sample_format
                );

                println!(
                    "[VOICE AUDIO] Capture frame size={} mono samples; raw PCM i16 payload bytes={} per frame",
                    runtime.frame_sample_count(),
                    runtime.frame_sample_count() * 2
                );

                self.device_logged = true;
                self.runtime = Some(runtime);
            }
            Err(error) => {
                if !self.device_logged {
                    println!("[VOICE AUDIO] No usable default input device: {}", error);
                    println!(
                        "[VOICE AUDIO] Capture debug unavailable; continuing without microphone input"
                    );
                    self.device_logged = true;
                }
            }
        }
    }
}

pub fn generate_debug_voice_frame(sample_rate_hz: u32) -> VoiceAudioFrame {
    generate_debug_voice_tone_frame(
        sample_rate_hz,
        DEFAULT_VOICE_FRAME_MS,
        DEFAULT_DEBUG_VOICE_TONE_FREQUENCY_HZ,
        DEFAULT_DEBUG_VOICE_TONE_GAIN,
    )
}

pub fn generate_debug_voice_payload(sample_rate_hz: u32) -> Vec<u8> {
    generate_debug_voice_frame(sample_rate_hz).encode_payload()
}

pub fn generate_debug_voice_tone_frame(
    sample_rate_hz: u32,
    frame_ms: u32,
    frequency_hz: f32,
    gain: f32,
) -> VoiceAudioFrame {
    let sample_count = frame_sample_count_for_sample_rate(sample_rate_hz, frame_ms);
    let sample_rate = sample_rate_hz.max(1) as f32;
    let frequency = frequency_hz.max(1.0);
    let gain = gain.clamp(0.0, 1.0);
    let fade_samples = (sample_count / 8).max(1);

    let samples = (0..sample_count)
        .map(|index| {
            let t = index as f32 / sample_rate;
            let raw = (std::f32::consts::TAU * frequency * t).sin();
            let envelope = debug_tone_envelope(index, sample_count, fade_samples);
            clamp_sample(raw * gain * envelope)
        })
        .collect();

    VoiceAudioFrame::new(samples, sample_rate_hz)
}

fn debug_tone_envelope(index: usize, sample_count: usize, fade_samples: usize) -> f32 {
    if sample_count <= fade_samples * 2 {
        return 1.0;
    }

    if index < fade_samples {
        return index as f32 / fade_samples as f32;
    }

    let remaining = sample_count.saturating_sub(index + 1);
    if remaining < fade_samples {
        return remaining as f32 / fade_samples as f32;
    }

    1.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 0.0001,
            "actual={} expected={}",
            actual,
            expected
        );
    }

    #[test]
    fn debug_voice_frame_uses_default_20ms_48khz_shape() {
        let frame = generate_debug_voice_frame(DEFAULT_VOICE_SAMPLE_RATE_HZ);

        assert_eq!(frame.sample_rate_hz, DEFAULT_VOICE_SAMPLE_RATE_HZ);
        assert_eq!(frame.sample_count(), 960);
    }

    #[test]
    fn debug_voice_payload_is_valid_pcm_i16_le() {
        let payload = generate_debug_voice_payload(DEFAULT_VOICE_SAMPLE_RATE_HZ);
        let decoded = decode_pcm_i16_le(&payload).expect("debug payload should decode");

        assert_eq!(payload.len(), 1_920);
        assert_eq!(decoded.len(), 960);
        assert!(decoded.iter().all(|sample| (-1.0..=1.0).contains(sample)));
    }

    #[test]
    fn debug_voice_frame_is_activity_detectable() {
        let frame = generate_debug_voice_frame(DEFAULT_VOICE_SAMPLE_RATE_HZ);
        let activity = frame.activity();

        assert!(activity.active);
        assert!(activity.rms > DEFAULT_VOICE_ACTIVITY_RMS_THRESHOLD);
        assert!(activity.peak > DEFAULT_VOICE_ACTIVITY_PEAK_THRESHOLD);
    }

    #[test]
    fn custom_debug_tone_frame_respects_requested_shape() {
        let frame = generate_debug_voice_tone_frame(1_000, 20, 440.0, 0.10);

        assert_eq!(frame.sample_rate_hz, 1_000);
        assert_eq!(frame.sample_count(), 20);
        assert!(frame.samples.iter().all(|sample| (-1.0..=1.0).contains(sample)));
    }

    #[test]
    fn open_mic_summary_returns_none_for_empty_reports() {
        assert_eq!(
            VoiceOpenMicDebugSummary::from_reports("lobby", &[]),
            None
        );
    }

    #[test]
    fn open_mic_summary_counts_active_and_inactive_frames() {
        let active_frame = VoiceAudioFrame::new(vec![0.10; 32], 48_000);
        let inactive_frame = VoiceAudioFrame::silence(32, 48_000);
        let active_payload = active_frame.encode_payload();
        let inactive_payload = inactive_frame.encode_payload();

        let reports = vec![
            VoiceDebugFrameReport {
                activity: active_frame.activity(),
                payload_len: active_payload.len(),
                payload: active_payload,
                frame: active_frame,
            },
            VoiceDebugFrameReport {
                activity: inactive_frame.activity(),
                payload_len: inactive_payload.len(),
                payload: inactive_payload,
                frame: inactive_frame,
            },
        ];

        let summary = VoiceOpenMicDebugSummary::from_reports("match", &reports)
            .expect("summary should exist");

        assert_eq!(summary.context_label, "match");
        assert_eq!(summary.frame_count, 2);
        assert_eq!(summary.active_frame_count, 1);
        assert!(summary.has_voice_activity());
        assert_eq!(summary.frame_sample_count, Some(32));
        assert_eq!(summary.payload_len, Some(64));
        assert!(summary.first_active_rms.unwrap() > DEFAULT_VOICE_ACTIVITY_RMS_THRESHOLD);
    }

    #[test]
    fn open_mic_summary_handles_no_active_frames() {
        let frame = VoiceAudioFrame::silence(16, 48_000);
        let payload = frame.encode_payload();

        let reports = vec![VoiceDebugFrameReport {
            activity: frame.activity(),
            payload_len: payload.len(),
            payload,
            frame,
        }];

        let summary = VoiceOpenMicDebugSummary::from_reports("lobby", &reports)
            .expect("summary should exist");

        assert_eq!(summary.frame_count, 1);
        assert_eq!(summary.active_frame_count, 0);
        assert!(!summary.has_voice_activity());
        assert_eq!(summary.first_active_rms, None);
        assert_eq!(summary.first_active_peak, None);
    }

    #[test]
    fn debug_frame_report_can_store_payload_and_payload_length() {
        let frame = VoiceAudioFrame::new(vec![0.25, -0.25], 48_000);
        let activity = frame.activity();
        let payload = frame.encode_payload();
        let payload_len = payload.len();

        let report = VoiceDebugFrameReport {
            frame,
            activity,
            payload,
            payload_len,
        };

        assert_eq!(report.payload_len, 4);
        assert_eq!(report.payload.len(), report.payload_len);

        let decoded = decode_pcm_i16_le(&report.payload).expect("debug payload should decode");

        assert_eq!(decoded.len(), 2);
        assert_close(decoded[0], 0.25);
        assert_close(decoded[1], -0.25);
    }
}
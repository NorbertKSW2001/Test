use crate::audio::voice_io::{
    VoiceActivityStats,
    VoiceAudioFrame,
    VoiceDebugFrameReport,
    DEFAULT_VOICE_FRAME_MS,
};

pub const DEFAULT_VOICE_CAPTURE_HANGOVER_FRAMES: usize = 5;
pub const DEFAULT_VOICE_CAPTURE_TARGET_RMS: f32 = 0.08;
pub const DEFAULT_VOICE_CAPTURE_MIN_RMS_FOR_GAIN: f32 = 0.012;
pub const DEFAULT_VOICE_CAPTURE_MAX_GAIN: f32 = 2.0;
pub const DEFAULT_VOICE_CAPTURE_DIAGNOSTIC_INTERVAL_FRAMES: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VoiceCaptureTuningConfig {
    pub hangover_frames: usize,
    pub target_rms: f32,
    pub min_rms_for_gain: f32,
    pub max_gain: f32,
    pub diagnostic_interval_frames: usize,
}

impl Default for VoiceCaptureTuningConfig {
    fn default() -> Self {
        Self {
            hangover_frames: DEFAULT_VOICE_CAPTURE_HANGOVER_FRAMES,
            target_rms: DEFAULT_VOICE_CAPTURE_TARGET_RMS,
            min_rms_for_gain: DEFAULT_VOICE_CAPTURE_MIN_RMS_FOR_GAIN,
            max_gain: DEFAULT_VOICE_CAPTURE_MAX_GAIN,
            diagnostic_interval_frames: DEFAULT_VOICE_CAPTURE_DIAGNOSTIC_INTERVAL_FRAMES,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct VoiceCaptureDiagnosticsSnapshot {
    pub source_frames: usize,
    pub originally_active_frames: usize,
    pub hangover_frames: usize,
    pub output_frames: usize,
    pub dropped_inactive_frames: usize,
    pub average_input_rms: f32,
    pub peak_input: f32,
    pub average_applied_gain: f32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct VoiceCaptureDiagnosticsAccumulator {
    source_frames: usize,
    originally_active_frames: usize,
    hangover_frames: usize,
    output_frames: usize,
    dropped_inactive_frames: usize,
    rms_sum: f32,
    peak_input: f32,
    gain_sum: f32,
    gained_frame_count: usize,
}

impl VoiceCaptureDiagnosticsAccumulator {
    fn record_source_frame(&mut self, activity: VoiceActivityStats) {
        self.source_frames += 1;
        self.rms_sum += activity.rms;
        self.peak_input = self.peak_input.max(activity.peak);

        if activity.active {
            self.originally_active_frames += 1;
        }
    }

    fn record_output_frame(&mut self, applied_gain: f32, was_hangover: bool) {
        self.output_frames += 1;
        self.gain_sum += applied_gain;
        self.gained_frame_count += 1;

        if was_hangover {
            self.hangover_frames += 1;
        }
    }

    fn record_dropped_inactive_frame(&mut self) {
        self.dropped_inactive_frames += 1;
    }

    fn snapshot(self) -> VoiceCaptureDiagnosticsSnapshot {
        VoiceCaptureDiagnosticsSnapshot {
            source_frames: self.source_frames,
            originally_active_frames: self.originally_active_frames,
            hangover_frames: self.hangover_frames,
            output_frames: self.output_frames,
            dropped_inactive_frames: self.dropped_inactive_frames,
            average_input_rms: if self.source_frames == 0 {
                0.0
            } else {
                self.rms_sum / self.source_frames as f32
            },
            peak_input: self.peak_input,
            average_applied_gain: if self.gained_frame_count == 0 {
                1.0
            } else {
                self.gain_sum / self.gained_frame_count as f32
            },
        }
    }

    fn reset(&mut self) {
        *self = Self::default();
    }
}

#[derive(Debug, Clone)]
pub struct VoiceCaptureProcessor {
    config: VoiceCaptureTuningConfig,
    hangover_remaining_frames: usize,
    diagnostics: VoiceCaptureDiagnosticsAccumulator,
    frames_since_last_diagnostic_log: usize,
}

impl VoiceCaptureProcessor {
    pub fn new(config: VoiceCaptureTuningConfig) -> Self {
        Self {
            config,
            hangover_remaining_frames: 0,
            diagnostics: VoiceCaptureDiagnosticsAccumulator::default(),
            frames_since_last_diagnostic_log: 0,
        }
    }

    pub fn reset(&mut self) {
        self.hangover_remaining_frames = 0;
        self.diagnostics.reset();
        self.frames_since_last_diagnostic_log = 0;
    }

    pub fn config(&self) -> VoiceCaptureTuningConfig {
        self.config
    }

    pub fn hangover_remaining_frames(&self) -> usize {
        self.hangover_remaining_frames
    }

    pub fn process_frames(
        &mut self,
        frames: &[VoiceDebugFrameReport],
        context_label: &str,
        endpoint_label: &str,
    ) -> Vec<VoiceDebugFrameReport> {
        let mut output = Vec::new();

        for report in frames {
            self.diagnostics.record_source_frame(report.activity);
            self.frames_since_last_diagnostic_log += 1;

            let originally_active = report.activity.active;

            if originally_active {
                self.hangover_remaining_frames = self.config.hangover_frames;
            }

            let use_hangover = !originally_active && self.hangover_remaining_frames > 0;
            let should_output = originally_active || use_hangover;

            if !should_output {
                self.diagnostics.record_dropped_inactive_frame();
                self.maybe_log_diagnostics(context_label, endpoint_label);
                continue;
            }

            if use_hangover {
                self.hangover_remaining_frames =
                    self.hangover_remaining_frames.saturating_sub(1);
            }

            let applied_gain = capture_gain_for_activity(report.activity, self.config);
            let processed = processed_voice_capture_report(report, applied_gain, should_output);

            self.diagnostics
                .record_output_frame(applied_gain, use_hangover);

            output.push(processed);
            self.maybe_log_diagnostics(context_label, endpoint_label);
        }

        output
    }

    fn maybe_log_diagnostics(&mut self, context_label: &str, endpoint_label: &str) {
        if self.frames_since_last_diagnostic_log < self.config.diagnostic_interval_frames.max(1) {
            return;
        }

        let snapshot = self.diagnostics.snapshot();

        println!(
            "[VOICE CAPTURE] endpoint={} context={} source_frames={} originally_active={} hangover={} output_frames={} dropped_inactive={} avg_rms={:.4} peak={:.4} avg_gain={:.3} hangover_remaining={}",
            endpoint_label,
            context_label,
            snapshot.source_frames,
            snapshot.originally_active_frames,
            snapshot.hangover_frames,
            snapshot.output_frames,
            snapshot.dropped_inactive_frames,
            snapshot.average_input_rms,
            snapshot.peak_input,
            snapshot.average_applied_gain,
            self.hangover_remaining_frames
        );

        self.frames_since_last_diagnostic_log = 0;
        self.diagnostics.reset();
    }
}

impl Default for VoiceCaptureProcessor {
    fn default() -> Self {
        Self::new(VoiceCaptureTuningConfig::default())
    }
}

fn processed_voice_capture_report(
    report: &VoiceDebugFrameReport,
    applied_gain: f32,
    active: bool,
) -> VoiceDebugFrameReport {
    let samples = report
        .frame
        .samples
        .iter()
        .copied()
        .map(|sample| clamp_voice_sample(sample * applied_gain))
        .collect::<Vec<_>>();

    let frame = VoiceAudioFrame::new(samples, report.frame.sample_rate_hz);
    let mut activity = frame.activity();

    if active {
        activity.active = true;
    }

    let payload = frame.encode_payload_i16();
    let payload_len = payload.len();

    VoiceDebugFrameReport {
        activity,
        payload_len,
        payload,
        frame,
    }
}

fn capture_gain_for_activity(
    activity: VoiceActivityStats,
    config: VoiceCaptureTuningConfig,
) -> f32 {
    if !activity.rms.is_finite() || activity.rms < config.min_rms_for_gain {
        return 1.0;
    }

    if config.target_rms <= 0.0 {
        return 1.0;
    }

    let desired_gain = config.target_rms / activity.rms;

    desired_gain
        .clamp(1.0, config.max_gain.max(1.0))
}

fn clamp_voice_sample(sample: f32) -> f32 {
    if sample.is_nan() {
        0.0
    } else {
        sample.clamp(-1.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn active_report(samples: Vec<f32>) -> VoiceDebugFrameReport {
        let frame = VoiceAudioFrame::new(samples, 48_000);
        let payload = frame.encode_payload_i16();

        VoiceDebugFrameReport {
            activity: frame.activity(),
            payload_len: payload.len(),
            payload,
            frame,
        }
    }

    fn inactive_report(sample_count: usize) -> VoiceDebugFrameReport {
        let frame = VoiceAudioFrame::silence(sample_count, 48_000);
        let payload = frame.encode_payload_i16();

        VoiceDebugFrameReport {
            activity: VoiceActivityStats {
                rms: 0.0,
                peak: 0.0,
                active: false,
            },
            payload_len: payload.len(),
            payload,
            frame,
        }
    }

    #[test]
    fn capture_gain_boosts_quiet_active_speech_up_to_cap() {
        let config = VoiceCaptureTuningConfig {
            target_rms: 0.08,
            min_rms_for_gain: 0.01,
            max_gain: 2.0,
            ..Default::default()
        };

        let gain = capture_gain_for_activity(
            VoiceActivityStats {
                rms: 0.02,
                peak: 0.05,
                active: true,
            },
            config,
        );

        assert_eq!(gain, 2.0);
    }

    #[test]
    fn capture_gain_does_not_boost_noise_floor() {
        let config = VoiceCaptureTuningConfig {
            target_rms: 0.08,
            min_rms_for_gain: 0.01,
            max_gain: 2.0,
            ..Default::default()
        };

        let gain = capture_gain_for_activity(
            VoiceActivityStats {
                rms: 0.004,
                peak: 0.006,
                active: false,
            },
            config,
        );

        assert_eq!(gain, 1.0);
    }

    #[test]
    fn processor_outputs_active_frames() {
        let mut processor = VoiceCaptureProcessor::default();
        let frames = vec![active_report(vec![0.05; 960])];

        let processed = processor.process_frames(&frames, "lobby", "test");

        assert_eq!(processed.len(), 1);
        assert!(processed[0].activity.active);
        assert_eq!(processed[0].frame.sample_count(), 960);
        assert_eq!(processed[0].payload_len, 1_920);
    }

    #[test]
    fn processor_drops_inactive_without_hangover() {
        let mut processor = VoiceCaptureProcessor::default();
        let frames = vec![inactive_report(960)];

        let processed = processor.process_frames(&frames, "lobby", "test");

        assert!(processed.is_empty());
    }

    #[test]
    fn processor_keeps_trailing_frames_during_hangover() {
        let mut processor = VoiceCaptureProcessor::new(VoiceCaptureTuningConfig {
            hangover_frames: 2,
            ..Default::default()
        });

        let frames = vec![
            active_report(vec![0.05; 960]),
            inactive_report(960),
            inactive_report(960),
            inactive_report(960),
        ];

        let processed = processor.process_frames(&frames, "lobby", "test");

        assert_eq!(processed.len(), 3);
        assert!(processed[0].activity.active);
        assert!(processed[1].activity.active);
        assert!(processed[2].activity.active);
        assert_eq!(processor.hangover_remaining_frames(), 0);
    }

    #[test]
    fn processor_recomputes_payload_after_gain() {
        let mut processor = VoiceCaptureProcessor::new(VoiceCaptureTuningConfig {
            target_rms: 0.08,
            min_rms_for_gain: 0.01,
            max_gain: 2.0,
            ..Default::default()
        });

        let frames = vec![active_report(vec![0.02; 960])];
        let processed = processor.process_frames(&frames, "lobby", "test");

        assert_eq!(processed.len(), 1);
        assert_eq!(processed[0].payload_len, 1_920);
        assert_ne!(processed[0].payload, frames[0].payload);
        assert!(processed[0].activity.rms > frames[0].activity.rms);
    }

    #[test]
    fn processor_reset_clears_hangover() {
        let mut processor = VoiceCaptureProcessor::new(VoiceCaptureTuningConfig {
            hangover_frames: 2,
            ..Default::default()
        });

        let frames = vec![active_report(vec![0.05; 960])];
        let _ = processor.process_frames(&frames, "lobby", "test");
        assert!(processor.hangover_remaining_frames() > 0);

        processor.reset();

        assert_eq!(processor.hangover_remaining_frames(), 0);
    }

    #[test]
    fn default_frame_ms_remains_twenty() {
        assert_eq!(DEFAULT_VOICE_FRAME_MS, 20);
    }
}
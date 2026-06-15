use super::codec::clamp_sample;

pub const DEFAULT_VOICE_SMOOTHING_RAMP_MS: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoiceSmoothingConfig {
    pub ramp_ms: u32,
}

impl VoiceSmoothingConfig {
    pub fn new(ramp_ms: u32) -> Self {
        Self {
            ramp_ms,
        }
    }

    pub fn disabled() -> Self {
        Self {
            ramp_ms: 0,
        }
    }

    pub fn ramp_sample_count(self, sample_rate_hz: u32) -> usize {
        smoothing_ramp_sample_count(sample_rate_hz, self.ramp_ms)
    }
}

impl Default for VoiceSmoothingConfig {
    fn default() -> Self {
        Self {
            ramp_ms: DEFAULT_VOICE_SMOOTHING_RAMP_MS,
        }
    }
}

pub fn smoothing_ramp_sample_count(sample_rate_hz: u32, ramp_ms: u32) -> usize {
    if sample_rate_hz == 0 || ramp_ms == 0 {
        return 0;
    }

    ((sample_rate_hz as u64 * ramp_ms as u64) / 1_000) as usize
}

pub fn smooth_frame_start_from_previous_sample(
    samples: &mut [f32],
    previous_sample: f32,
    ramp_samples: usize,
) -> bool {
    if samples.is_empty() || ramp_samples == 0 {
        return false;
    }

    let ramp_len = samples.len().min(ramp_samples);
    if ramp_len == 0 {
        return false;
    }

    let previous_sample = clamp_sample(previous_sample);

    for index in 0..ramp_len {
        let target = clamp_sample(samples[index]);
        let alpha = (index + 1) as f32 / ramp_len as f32;
        samples[index] = clamp_sample(previous_sample * (1.0 - alpha) + target * alpha);
    }

    true
}

pub fn last_sample(samples: &[f32]) -> Option<f32> {
    samples.last().copied().map(clamp_sample)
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
    fn smoothing_ramp_sample_count_uses_requested_ms() {
        assert_eq!(smoothing_ramp_sample_count(48_000, 2), 96);
        assert_eq!(smoothing_ramp_sample_count(48_000, 0), 0);
        assert_eq!(smoothing_ramp_sample_count(0, 2), 0);
        assert_eq!(smoothing_ramp_sample_count(1_000, 5), 5);
    }

    #[test]
    fn smoothing_config_defaults_to_short_ramp() {
        let config = VoiceSmoothingConfig::default();

        assert_eq!(config.ramp_ms, DEFAULT_VOICE_SMOOTHING_RAMP_MS);
        assert_eq!(config.ramp_sample_count(48_000), 96);
    }

    #[test]
    fn smoothing_config_can_be_disabled() {
        let config = VoiceSmoothingConfig::disabled();

        assert_eq!(config.ramp_ms, 0);
        assert_eq!(config.ramp_sample_count(48_000), 0);
    }

    #[test]
    fn smooth_frame_start_ramps_from_previous_sample() {
        let mut samples = vec![1.0, 1.0, 1.0, 1.0];

        let applied = smooth_frame_start_from_previous_sample(&mut samples, 0.0, 4);

        assert!(applied);
        assert_close(samples[0], 0.25);
        assert_close(samples[1], 0.50);
        assert_close(samples[2], 0.75);
        assert_close(samples[3], 1.00);
    }

    #[test]
    fn smooth_frame_start_only_affects_ramp_region() {
        let mut samples = vec![1.0, 1.0, 1.0, 1.0];

        let applied = smooth_frame_start_from_previous_sample(&mut samples, 0.0, 2);

        assert!(applied);
        assert_close(samples[0], 0.50);
        assert_close(samples[1], 1.00);
        assert_close(samples[2], 1.00);
        assert_close(samples[3], 1.00);
    }

    #[test]
    fn smooth_frame_start_handles_short_frames() {
        let mut samples = vec![1.0, 1.0];

        let applied = smooth_frame_start_from_previous_sample(&mut samples, 0.0, 96);

        assert!(applied);
        assert_close(samples[0], 0.50);
        assert_close(samples[1], 1.00);
    }

    #[test]
    fn smooth_frame_start_clamps_previous_sample_and_output() {
        let mut samples = vec![2.0, 2.0];

        let applied = smooth_frame_start_from_previous_sample(&mut samples, -2.0, 2);

        assert!(applied);
        assert!(samples.iter().all(|sample| (-1.0..=1.0).contains(sample)));
        assert_close(samples[0], 0.0);
        assert_close(samples[1], 1.0);
    }

    #[test]
    fn smooth_frame_start_returns_false_for_empty_or_zero_ramp() {
        let mut empty = Vec::new();
        assert!(!smooth_frame_start_from_previous_sample(&mut empty, 1.0, 4));

        let mut samples = vec![1.0, 1.0];
        assert!(!smooth_frame_start_from_previous_sample(&mut samples, 0.0, 0));
        assert_eq!(samples, vec![1.0, 1.0]);
    }

    #[test]
    fn last_sample_returns_clamped_last_sample() {
        assert_eq!(last_sample(&[]), None);
        assert_eq!(last_sample(&[0.25, 2.0]), Some(1.0));
        assert_eq!(last_sample(&[0.25, f32::NAN]), Some(0.0));
    }
}
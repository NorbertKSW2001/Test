use super::{
    DEFAULT_VOICE_ACTIVITY_PEAK_THRESHOLD,
    DEFAULT_VOICE_ACTIVITY_RMS_THRESHOLD,
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VoiceActivityStats {
    pub rms: f32,
    pub peak: f32,
    pub active: bool,
}

pub fn analyse_voice_activity(samples: &[f32]) -> VoiceActivityStats {
    if samples.is_empty() {
        return VoiceActivityStats {
            rms: 0.0,
            peak: 0.0,
            active: false,
        };
    }

    let mut sum_squares = 0.0;
    let mut peak = 0.0;

    for sample in samples {
        let abs = sample.abs();
        sum_squares += sample * sample;

        if abs > peak {
            peak = abs;
        }
    }

    let rms = (sum_squares / samples.len() as f32).sqrt();

    VoiceActivityStats {
        rms,
        peak,
        active: rms >= DEFAULT_VOICE_ACTIVITY_RMS_THRESHOLD
            || peak >= DEFAULT_VOICE_ACTIVITY_PEAK_THRESHOLD,
    }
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
    fn voice_activity_detects_silence_and_activity() {
        let silence = analyse_voice_activity(&[0.0; 128]);

        assert!(!silence.active);
        assert_eq!(silence.rms, 0.0);
        assert_eq!(silence.peak, 0.0);

        let active = analyse_voice_activity(&[0.10; 128]);

        assert!(active.active);
        assert_close(active.peak, 0.10);
    }

    #[test]
    fn voice_activity_peak_can_trigger_even_when_rms_is_low() {
        let mut samples = vec![0.0; 256];
        samples[100] = DEFAULT_VOICE_ACTIVITY_PEAK_THRESHOLD + 0.01;

        let stats = analyse_voice_activity(&samples);

        assert!(stats.active);
    }

    #[test]
    fn voice_activity_empty_input_is_inactive() {
        let stats = analyse_voice_activity(&[]);

        assert_eq!(
            stats,
            VoiceActivityStats {
                rms: 0.0,
                peak: 0.0,
                active: false,
            }
        );
    }
}
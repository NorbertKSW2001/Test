use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoicePayloadDecodeError {
    LengthNotMultipleOfFour { len: usize },
    LengthNotMultipleOfTwo { len: usize },
}

impl fmt::Display for VoicePayloadDecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LengthNotMultipleOfFour { len } => {
                write!(f, "PCM f32 payload length {} is not divisible by 4", len)
            }
            Self::LengthNotMultipleOfTwo { len } => {
                write!(f, "PCM i16 payload length {} is not divisible by 2", len)
            }
        }
    }
}

impl std::error::Error for VoicePayloadDecodeError {}

pub fn encode_pcm_f32_le(samples: &[f32]) -> Vec<u8> {
    let mut payload = Vec::with_capacity(samples.len() * 4);

    for sample in samples {
        payload.extend_from_slice(&clamp_sample(*sample).to_le_bytes());
    }

    payload
}

pub fn decode_pcm_f32_le(payload: &[u8]) -> Result<Vec<f32>, VoicePayloadDecodeError> {
    if payload.len() % 4 != 0 {
        return Err(VoicePayloadDecodeError::LengthNotMultipleOfFour { len: payload.len() });
    }

    Ok(payload
        .chunks_exact(4)
        .map(|chunk| {
            clamp_sample(f32::from_le_bytes([
                chunk[0],
                chunk[1],
                chunk[2],
                chunk[3],
            ]))
        })
        .collect())
}

pub fn encode_pcm_i16_le(samples: &[f32]) -> Vec<u8> {
    let mut payload = Vec::with_capacity(samples.len() * 2);

    for sample in samples {
        let sample = clamp_sample(*sample);
        let encoded = if sample <= -1.0 {
            i16::MIN
        } else {
            (sample * i16::MAX as f32).round() as i16
        };

        payload.extend_from_slice(&encoded.to_le_bytes());
    }

    payload
}

pub fn decode_pcm_i16_le(payload: &[u8]) -> Result<Vec<f32>, VoicePayloadDecodeError> {
    if payload.len() % 2 != 0 {
        return Err(VoicePayloadDecodeError::LengthNotMultipleOfTwo { len: payload.len() });
    }

    Ok(payload
        .chunks_exact(2)
        .map(|chunk| {
            let encoded = i16::from_le_bytes([chunk[0], chunk[1]]);

            if encoded == i16::MIN {
                -1.0
            } else {
                clamp_sample(encoded as f32 / i16::MAX as f32)
            }
        })
        .collect())
}

pub fn apply_gain(samples: &[f32], gain: f32) -> Vec<f32> {
    let gain = gain.clamp(0.0, 1.0);

    samples
        .iter()
        .map(|sample| clamp_sample(*sample * gain))
        .collect()
}

pub fn clamp_sample(sample: f32) -> f32 {
    if sample.is_nan() {
        0.0
    } else {
        sample.clamp(-1.0, 1.0)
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
    fn encode_pcm_f32_le_writes_four_bytes_per_sample() {
        let payload = encode_pcm_f32_le(&[0.0, 0.5, -0.5]);

        assert_eq!(payload.len(), 12);
    }

    #[test]
    fn decode_pcm_f32_le_round_trips_samples() {
        let samples = vec![0.0, 0.5, -0.5, 1.0, -1.0];
        let payload = encode_pcm_f32_le(&samples);
        let decoded = decode_pcm_f32_le(&payload).expect("payload should decode");

        assert_eq!(decoded.len(), samples.len());

        for (actual, expected) in decoded.iter().zip(samples.iter()) {
            assert_close(*actual, *expected);
        }
    }

    #[test]
    fn decode_pcm_f32_le_rejects_payload_lengths_not_divisible_by_four() {
        let error = decode_pcm_f32_le(&[1, 2, 3]).expect_err("invalid length should fail");

        assert_eq!(
            error,
            VoicePayloadDecodeError::LengthNotMultipleOfFour { len: 3 }
        );
    }

    #[test]
    fn encode_pcm_i16_le_writes_two_bytes_per_sample() {
        let payload = encode_pcm_i16_le(&[0.0, 0.5, -0.5]);

        assert_eq!(payload.len(), 6);
    }

    #[test]
    fn decode_pcm_i16_le_round_trips_samples_approximately() {
        let samples = vec![0.0, 0.5, -0.5, 1.0, -1.0];
        let payload = encode_pcm_i16_le(&samples);
        let decoded = decode_pcm_i16_le(&payload).expect("payload should decode");

        assert_eq!(decoded.len(), samples.len());

        for (actual, expected) in decoded.iter().zip(samples.iter()) {
            assert_close(*actual, *expected);
        }
    }

    #[test]
    fn decode_pcm_i16_le_rejects_odd_payload_lengths() {
        let error = decode_pcm_i16_le(&[1, 2, 3]).expect_err("invalid length should fail");

        assert_eq!(
            error,
            VoicePayloadDecodeError::LengthNotMultipleOfTwo { len: 3 }
        );
    }

    #[test]
    fn encoding_and_decoding_f32_clamps_invalid_sample_ranges() {
        let payload = encode_pcm_f32_le(&[2.0, -2.0, f32::NAN]);
        let decoded = decode_pcm_f32_le(&payload).expect("payload should decode");

        assert_eq!(decoded, vec![1.0, -1.0, 0.0]);
    }

    #[test]
    fn encoding_and_decoding_i16_clamps_invalid_sample_ranges() {
        let payload = encode_pcm_i16_le(&[2.0, -2.0, f32::NAN]);
        let decoded = decode_pcm_i16_le(&payload).expect("payload should decode");

        assert_eq!(decoded, vec![1.0, -1.0, 0.0]);
    }

    #[test]
    fn i16_min_decodes_to_negative_one() {
        let payload = i16::MIN.to_le_bytes();

        let decoded = decode_pcm_i16_le(&payload).expect("payload should decode");

        assert_eq!(decoded, vec![-1.0]);
    }

    #[test]
    fn apply_gain_scales_and_clamps_samples() {
        assert_eq!(apply_gain(&[0.8, -0.8], 0.5), vec![0.4, -0.4]);
        assert_eq!(apply_gain(&[0.8, -0.8], 0.0), vec![0.0, -0.0]);
        assert_eq!(apply_gain(&[0.8, -0.8], 2.0), vec![0.8, -0.8]);
    }

    #[test]
    fn clamp_sample_handles_nan_and_bounds() {
        assert_eq!(clamp_sample(f32::NAN), 0.0);
        assert_eq!(clamp_sample(2.0), 1.0);
        assert_eq!(clamp_sample(-2.0), -1.0);
        assert_eq!(clamp_sample(0.25), 0.25);
    }
}
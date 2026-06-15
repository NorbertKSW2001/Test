use std::collections::VecDeque;

use super::activity::{
    analyse_voice_activity,
    VoiceActivityStats,
};
use super::codec::{
    apply_gain,
    clamp_sample,
    encode_pcm_f32_le,
    encode_pcm_i16_le,
};

#[derive(Debug, Clone, PartialEq)]
pub struct VoiceAudioFrame {
    pub samples: Vec<f32>,
    pub sample_rate_hz: u32,
}

impl VoiceAudioFrame {
    pub fn new(samples: Vec<f32>, sample_rate_hz: u32) -> Self {
        Self {
            samples: samples.into_iter().map(clamp_sample).collect(),
            sample_rate_hz,
        }
    }

    pub fn silence(sample_count: usize, sample_rate_hz: u32) -> Self {
        Self {
            samples: vec![0.0; sample_count],
            sample_rate_hz,
        }
    }

    pub fn sample_count(&self) -> usize {
        self.samples.len()
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    pub fn with_gain(&self, gain: f32) -> Self {
        Self::new(apply_gain(&self.samples, gain), self.sample_rate_hz)
    }

    pub fn activity(&self) -> VoiceActivityStats {
        analyse_voice_activity(&self.samples)
    }

    pub fn encode_payload(&self) -> Vec<u8> {
        encode_pcm_i16_le(&self.samples)
    }

    pub fn encode_payload_i16(&self) -> Vec<u8> {
        encode_pcm_i16_le(&self.samples)
    }

    pub fn encode_payload_f32_legacy(&self) -> Vec<u8> {
        encode_pcm_f32_le(&self.samples)
    }
}

#[derive(Debug, Clone)]
pub struct VoiceFrameChunker {
    sample_rate_hz: u32,
    frame_sample_count: usize,
    pending_samples: VecDeque<f32>,
}

impl VoiceFrameChunker {
    pub fn new(sample_rate_hz: u32, frame_ms: u32) -> Self {
        Self {
            sample_rate_hz,
            frame_sample_count: frame_sample_count_for_sample_rate(sample_rate_hz, frame_ms),
            pending_samples: VecDeque::new(),
        }
    }

    pub fn push_samples(&mut self, samples: &[f32]) -> Vec<VoiceAudioFrame> {
        for sample in samples {
            self.pending_samples.push_back(clamp_sample(*sample));
        }

        let mut frames = Vec::new();

        while self.pending_samples.len() >= self.frame_sample_count {
            let mut frame_samples = Vec::with_capacity(self.frame_sample_count);

            for _ in 0..self.frame_sample_count {
                if let Some(sample) = self.pending_samples.pop_front() {
                    frame_samples.push(sample);
                }
            }

            frames.push(VoiceAudioFrame::new(frame_samples, self.sample_rate_hz));
        }

        frames
    }

    pub fn pending_sample_count(&self) -> usize {
        self.pending_samples.len()
    }

    pub fn frame_sample_count(&self) -> usize {
        self.frame_sample_count
    }
}

pub fn frame_sample_count_for_sample_rate(sample_rate_hz: u32, frame_ms: u32) -> usize {
    ((sample_rate_hz as u64 * frame_ms as u64) / 1_000).max(1) as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::voice_io::{
        decode_pcm_f32_le,
        decode_pcm_i16_le,
    };

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 0.0001,
            "actual={} expected={}",
            actual,
            expected
        );
    }

    #[test]
    fn frame_sample_count_uses_requested_frame_ms() {
        assert_eq!(frame_sample_count_for_sample_rate(48_000, 20), 960);
        assert_eq!(frame_sample_count_for_sample_rate(44_100, 20), 882);
        assert_eq!(frame_sample_count_for_sample_rate(1, 1), 1);
    }

    #[test]
    fn voice_audio_frame_clamps_samples_and_encodes_default_i16_payload() {
        let frame = VoiceAudioFrame::new(vec![2.0, -2.0, 0.25], 48_000);

        assert_eq!(frame.samples, vec![1.0, -1.0, 0.25]);
        assert_eq!(frame.encode_payload().len(), 6);
        assert_eq!(frame.encode_payload_i16().len(), 6);
        assert_eq!(frame.encode_payload_f32_legacy().len(), 12);
    }

    #[test]
    fn voice_audio_frame_default_payload_decodes_as_i16() {
        let frame = VoiceAudioFrame::new(vec![0.25, -0.25], 48_000);
        let payload = frame.encode_payload();

        let decoded = decode_pcm_i16_le(&payload).expect("payload should decode");

        assert_eq!(decoded.len(), 2);
        assert_close(decoded[0], 0.25);
        assert_close(decoded[1], -0.25);
    }

    #[test]
    fn voice_audio_frame_legacy_payload_decodes_as_f32() {
        let frame = VoiceAudioFrame::new(vec![0.25, -0.25], 48_000);
        let payload = frame.encode_payload_f32_legacy();

        let decoded = decode_pcm_f32_le(&payload).expect("payload should decode");

        assert_eq!(decoded, vec![0.25, -0.25]);
    }

    #[test]
    fn voice_audio_frame_with_gain_preserves_sample_rate() {
        let frame = VoiceAudioFrame::new(vec![0.8, -0.8], 44_100);
        let attenuated = frame.with_gain(0.25);

        assert_eq!(attenuated.sample_rate_hz, 44_100);
        assert_eq!(attenuated.samples, vec![0.2, -0.2]);
    }

    #[test]
    fn silence_frame_has_requested_size_and_rate() {
        let frame = VoiceAudioFrame::silence(32, 48_000);

        assert_eq!(frame.sample_count(), 32);
        assert_eq!(frame.sample_rate_hz, 48_000);
        assert!(frame.samples.iter().all(|sample| *sample == 0.0));
    }

    #[test]
    fn chunker_outputs_fixed_size_frames_in_order() {
        let mut chunker = VoiceFrameChunker::new(1_000, 20);

        assert_eq!(chunker.frame_sample_count(), 20);

        let frames = chunker.push_samples(&vec![0.25; 45]);

        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].sample_count(), 20);
        assert_eq!(frames[1].sample_count(), 20);
        assert_eq!(chunker.pending_sample_count(), 5);
    }

    #[test]
    fn chunker_clamps_input_samples() {
        let mut chunker = VoiceFrameChunker::new(1_000, 1);

        let frames = chunker.push_samples(&[2.0, -2.0]);

        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].samples, vec![1.0]);
        assert_eq!(frames[1].samples, vec![-1.0]);
    }
}
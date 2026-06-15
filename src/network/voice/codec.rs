use std::fmt;

use crate::audio::voice_io::{
    decode_pcm_f32_le,
    decode_pcm_i16_le,
    encode_pcm_i16_le,
    VoiceAudioFrame,
    VoiceDebugFrameReport,
};
use crate::network::dto::VoicePayloadFormatDto;
use crate::network::ids::NetworkPlayerId;

use opus::{
    Application as OpusApplication,
    Bitrate as OpusBitrate,
    Channels as OpusChannels,
    Decoder as OpusDecoder,
    Encoder as OpusEncoder,
};

pub const DEFAULT_OPUS_BITRATE_BPS: i32 = 32_000;
pub const DEFAULT_OPUS_MAX_PACKET_BYTES: usize = 512;

pub const SUPPORTED_VOICE_CODEC_SAMPLE_RATE_HZ: u32 = 48_000;
pub const SUPPORTED_VOICE_CODEC_FRAME_MS: u32 = 20;
pub const SUPPORTED_VOICE_CODEC_FRAME_SAMPLES: usize = 960;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceCodecKind {
    PcmI16Le,
    Opus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoiceCodecConfig {
    pub sample_rate_hz: u32,
    pub frame_ms: u32,
    pub opus_bitrate_bps: i32,
    pub opus_max_packet_bytes: usize,
}

impl VoiceCodecConfig {
    pub fn opus_default() -> Self {
        Self {
            sample_rate_hz: SUPPORTED_VOICE_CODEC_SAMPLE_RATE_HZ,
            frame_ms: SUPPORTED_VOICE_CODEC_FRAME_MS,
            opus_bitrate_bps: DEFAULT_OPUS_BITRATE_BPS,
            opus_max_packet_bytes: DEFAULT_OPUS_MAX_PACKET_BYTES,
        }
    }

    pub fn pcm_i16_default() -> Self {
        Self {
            sample_rate_hz: SUPPORTED_VOICE_CODEC_SAMPLE_RATE_HZ,
            frame_ms: SUPPORTED_VOICE_CODEC_FRAME_MS,
            opus_bitrate_bps: DEFAULT_OPUS_BITRATE_BPS,
            opus_max_packet_bytes: DEFAULT_OPUS_MAX_PACKET_BYTES,
        }
    }

    pub fn expected_sample_count(self) -> usize {
        expected_voice_codec_sample_count(self.sample_rate_hz, self.frame_ms)
    }
}

impl Default for VoiceCodecConfig {
    fn default() -> Self {
        Self::opus_default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoiceCodecError {
    UnsupportedSampleRate {
        actual_hz: u32,
        expected_hz: u32,
    },
    UnsupportedFrameMs {
        actual_ms: u32,
        expected_ms: u32,
    },
    UnsupportedSampleCount {
        actual_samples: usize,
        expected_samples: usize,
    },
    EmptyOpusPayload,
    PcmDecodeFailed(String),
    OpusEncoderCreateFailed(String),
    OpusDecoderCreateFailed(String),
    OpusEncoderConfigFailed(String),
    OpusEncodeFailed(String),
    OpusDecodeFailed(String),
}

impl std::fmt::Display for VoiceCodecError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedSampleRate {
                actual_hz,
                expected_hz,
            } => write!(
                f,
                "unsupported voice codec sample rate: actual={}Hz expected={}Hz",
                actual_hz, expected_hz
            ),
            Self::UnsupportedFrameMs {
                actual_ms,
                expected_ms,
            } => write!(
                f,
                "unsupported voice codec frame duration: actual={}ms expected={}ms",
                actual_ms, expected_ms
            ),
            Self::UnsupportedSampleCount {
                actual_samples,
                expected_samples,
            } => write!(
                f,
                "unsupported voice codec sample count: actual={} expected={}",
                actual_samples, expected_samples
            ),
            Self::EmptyOpusPayload => write!(f, "empty Opus payload"),
            Self::PcmDecodeFailed(error) => write!(f, "PCM decode failed: {}", error),
            Self::OpusEncoderCreateFailed(error) => {
                write!(f, "failed to create Opus encoder: {}", error)
            }
            Self::OpusDecoderCreateFailed(error) => {
                write!(f, "failed to create Opus decoder: {}", error)
            }
            Self::OpusEncoderConfigFailed(error) => {
                write!(f, "failed to configure Opus encoder: {}", error)
            }
            Self::OpusEncodeFailed(error) => write!(f, "Opus encode failed: {}", error),
            Self::OpusDecodeFailed(error) => write!(f, "Opus decode failed: {}", error),
        }
    }
}

impl std::error::Error for VoiceCodecError {}

#[derive(Debug, Clone, PartialEq)]
pub struct VoiceCodecFrame {
    pub kind: VoiceCodecKind,
    pub sample_rate_hz: u32,
    pub frame_ms: u32,
    pub payload: Vec<u8>,
}

impl VoiceCodecFrame {
    pub fn payload_len(&self) -> usize {
        self.payload.len()
    }
}

pub enum VoiceCodecEncoder {
    PcmI16Le {
        config: VoiceCodecConfig,
    },
    Opus {
        encoder: OpusEncoder,
        config: VoiceCodecConfig,
    },
}

impl fmt::Debug for VoiceCodecEncoder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PcmI16Le { config } => f
                .debug_struct("VoiceCodecEncoder::PcmI16Le")
                .field("config", config)
                .finish(),
            Self::Opus { config, .. } => f
                .debug_struct("VoiceCodecEncoder::Opus")
                .field("config", config)
                .finish_non_exhaustive(),
        }
    }
}

impl VoiceCodecEncoder {
    pub fn pcm_i16_default() -> Self {
        Self::PcmI16Le {
            config: VoiceCodecConfig::pcm_i16_default(),
        }
    }

    pub fn opus_default() -> Result<Self, VoiceCodecError> {
        Self::opus(VoiceCodecConfig::opus_default())
    }

    pub fn opus(config: VoiceCodecConfig) -> Result<Self, VoiceCodecError> {
        validate_codec_config(config)?;

        let mut encoder = OpusEncoder::new(
            config.sample_rate_hz,
            OpusChannels::Mono,
            OpusApplication::Voip,
        )
        .map_err(|error| VoiceCodecError::OpusEncoderCreateFailed(error.to_string()))?;

        encoder
            .set_bitrate(OpusBitrate::Bits(config.opus_bitrate_bps))
            .map_err(|error| VoiceCodecError::OpusEncoderConfigFailed(error.to_string()))?;

        Ok(Self::Opus { encoder, config })
    }

    pub fn kind(&self) -> VoiceCodecKind {
        match self {
            Self::PcmI16Le { .. } => VoiceCodecKind::PcmI16Le,
            Self::Opus { .. } => VoiceCodecKind::Opus,
        }
    }

    pub fn config(&self) -> VoiceCodecConfig {
        match self {
            Self::PcmI16Le { config } => *config,
            Self::Opus { config, .. } => *config,
        }
    }

    pub fn encode_frame(
        &mut self,
        frame: &VoiceAudioFrame,
    ) -> Result<VoiceCodecFrame, VoiceCodecError> {
        let config = self.config();

        validate_frame_for_config(frame, config)?;

        match self {
            Self::PcmI16Le { config } => Ok(VoiceCodecFrame {
                kind: VoiceCodecKind::PcmI16Le,
                sample_rate_hz: config.sample_rate_hz,
                frame_ms: config.frame_ms,
                payload: encode_pcm_i16_le(&frame.samples),
            }),
            Self::Opus { encoder, config } => {
                let pcm_i16 = frame
                    .samples
                    .iter()
                    .copied()
                    .map(f32_to_i16)
                    .collect::<Vec<_>>();

                let mut output = vec![0u8; config.opus_max_packet_bytes.max(1)];

                let encoded_len = encoder
                    .encode(&pcm_i16, &mut output)
                    .map_err(|error| VoiceCodecError::OpusEncodeFailed(error.to_string()))?;

                output.truncate(encoded_len);

                Ok(VoiceCodecFrame {
                    kind: VoiceCodecKind::Opus,
                    sample_rate_hz: config.sample_rate_hz,
                    frame_ms: config.frame_ms,
                    payload: output,
                })
            }
        }
    }
}

pub enum VoiceCodecDecoder {
    PcmI16Le {
        config: VoiceCodecConfig,
    },
    Opus {
        decoder: OpusDecoder,
        config: VoiceCodecConfig,
    },
}

impl fmt::Debug for VoiceCodecDecoder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PcmI16Le { config } => f
                .debug_struct("VoiceCodecDecoder::PcmI16Le")
                .field("config", config)
                .finish(),
            Self::Opus { config, .. } => f
                .debug_struct("VoiceCodecDecoder::Opus")
                .field("config", config)
                .finish_non_exhaustive(),
        }
    }
}

impl VoiceCodecDecoder {
    pub fn pcm_i16_default() -> Self {
        Self::PcmI16Le {
            config: VoiceCodecConfig::pcm_i16_default(),
        }
    }

    pub fn opus_default() -> Result<Self, VoiceCodecError> {
        Self::opus(VoiceCodecConfig::opus_default())
    }

    pub fn opus(config: VoiceCodecConfig) -> Result<Self, VoiceCodecError> {
        validate_codec_config(config)?;

        let decoder = OpusDecoder::new(config.sample_rate_hz, OpusChannels::Mono)
            .map_err(|error| VoiceCodecError::OpusDecoderCreateFailed(error.to_string()))?;

        Ok(Self::Opus { decoder, config })
    }

    pub fn kind(&self) -> VoiceCodecKind {
        match self {
            Self::PcmI16Le { .. } => VoiceCodecKind::PcmI16Le,
            Self::Opus { .. } => VoiceCodecKind::Opus,
        }
    }

    pub fn config(&self) -> VoiceCodecConfig {
        match self {
            Self::PcmI16Le { config } => *config,
            Self::Opus { config, .. } => *config,
        }
    }

    pub fn decode_frame(
        &mut self,
        encoded: &VoiceCodecFrame,
    ) -> Result<VoiceAudioFrame, VoiceCodecError> {
        let config = self.config();

        validate_encoded_frame_metadata(encoded, config)?;

        match self {
            Self::PcmI16Le { config } => {
                if encoded.kind != VoiceCodecKind::PcmI16Le {
                    return Err(VoiceCodecError::OpusDecodeFailed(format!(
                        "PCM decoder received {:?} frame",
                        encoded.kind
                    )));
                }

                let samples = decode_pcm_i16_le(&encoded.payload)
                    .map_err(|error| VoiceCodecError::PcmDecodeFailed(error.to_string()))?;

                Ok(VoiceAudioFrame::new(samples, config.sample_rate_hz))
            }
            Self::Opus { decoder, config } => {
                if encoded.kind != VoiceCodecKind::Opus {
                    return Err(VoiceCodecError::OpusDecodeFailed(format!(
                        "Opus decoder received {:?} frame",
                        encoded.kind
                    )));
                }

                if encoded.payload.is_empty() {
                    return Err(VoiceCodecError::EmptyOpusPayload);
                }

                let expected_samples = config.expected_sample_count();
                let mut pcm_i16 = vec![0i16; expected_samples];

                let decoded_samples = decoder
                    .decode(&encoded.payload, &mut pcm_i16, false)
                    .map_err(|error| VoiceCodecError::OpusDecodeFailed(error.to_string()))?;

                pcm_i16.truncate(decoded_samples);

                let samples = pcm_i16
                    .into_iter()
                    .map(i16_to_f32)
                    .collect::<Vec<_>>();

                Ok(VoiceAudioFrame::new(samples, config.sample_rate_hz))
            }
        }
    }
}

pub fn expected_voice_codec_sample_count(sample_rate_hz: u32, frame_ms: u32) -> usize {
    ((sample_rate_hz as u64 * frame_ms as u64) / 1_000).max(1) as usize
}

pub fn voice_payload_format_from_codec_kind(kind: VoiceCodecKind) -> VoicePayloadFormatDto {
    match kind {
        VoiceCodecKind::PcmI16Le => VoicePayloadFormatDto::PcmI16Le,
        VoiceCodecKind::Opus => VoicePayloadFormatDto::Opus,
    }
}

pub fn voice_codec_kind_from_payload_format(
    payload_format: VoicePayloadFormatDto,
) -> Option<VoiceCodecKind> {
    match payload_format {
        VoicePayloadFormatDto::PcmI16Le => Some(VoiceCodecKind::PcmI16Le),
        VoicePayloadFormatDto::Opus => Some(VoiceCodecKind::Opus),
        VoicePayloadFormatDto::PcmF32Le => None,
    }
}

pub fn encode_voice_report_with_encoder(
    encoder: &mut VoiceCodecEncoder,
    report: &VoiceDebugFrameReport,
) -> Result<VoiceCodecFrame, VoiceCodecError> {
    encoder.encode_frame(&report.frame)
}

fn validate_codec_config(config: VoiceCodecConfig) -> Result<(), VoiceCodecError> {
    if config.sample_rate_hz != SUPPORTED_VOICE_CODEC_SAMPLE_RATE_HZ {
        return Err(VoiceCodecError::UnsupportedSampleRate {
            actual_hz: config.sample_rate_hz,
            expected_hz: SUPPORTED_VOICE_CODEC_SAMPLE_RATE_HZ,
        });
    }

    if config.frame_ms != SUPPORTED_VOICE_CODEC_FRAME_MS {
        return Err(VoiceCodecError::UnsupportedFrameMs {
            actual_ms: config.frame_ms,
            expected_ms: SUPPORTED_VOICE_CODEC_FRAME_MS,
        });
    }

    Ok(())
}

fn validate_frame_for_config(
    frame: &VoiceAudioFrame,
    config: VoiceCodecConfig,
) -> Result<(), VoiceCodecError> {
    validate_codec_config(config)?;

    if frame.sample_rate_hz != config.sample_rate_hz {
        return Err(VoiceCodecError::UnsupportedSampleRate {
            actual_hz: frame.sample_rate_hz,
            expected_hz: config.sample_rate_hz,
        });
    }

    let expected_samples = config.expected_sample_count();

    if frame.sample_count() != expected_samples {
        return Err(VoiceCodecError::UnsupportedSampleCount {
            actual_samples: frame.sample_count(),
            expected_samples,
        });
    }

    Ok(())
}

fn validate_encoded_frame_metadata(
    encoded: &VoiceCodecFrame,
    config: VoiceCodecConfig,
) -> Result<(), VoiceCodecError> {
    validate_codec_config(config)?;

    if encoded.sample_rate_hz != config.sample_rate_hz {
        return Err(VoiceCodecError::UnsupportedSampleRate {
            actual_hz: encoded.sample_rate_hz,
            expected_hz: config.sample_rate_hz,
        });
    }

    if encoded.frame_ms != config.frame_ms {
        return Err(VoiceCodecError::UnsupportedFrameMs {
            actual_ms: encoded.frame_ms,
            expected_ms: config.frame_ms,
        });
    }

    Ok(())
}

fn f32_to_i16(sample: f32) -> i16 {
    let sample = clamp_voice_sample(sample);

    if sample <= -1.0 {
        i16::MIN
    } else {
        (sample * i16::MAX as f32).round() as i16
    }
}

fn i16_to_f32(sample: i16) -> f32 {
    if sample == i16::MIN {
        -1.0
    } else {
        sample as f32 / i16::MAX as f32
    }
}

fn clamp_voice_sample(sample: f32) -> f32 {
    if sample.is_nan() {
        0.0
    } else {
        sample.clamp(-1.0, 1.0)
    }
}

#[derive(Debug)]
struct VoiceSpeakerDecoderState {
    speaker_player_id: NetworkPlayerId,
    decoder: VoiceCodecDecoder,
}

#[derive(Debug, Default)]
pub struct VoicePlaybackDecoderRuntime {
    speaker_decoders: Vec<VoiceSpeakerDecoderState>,
}

impl VoicePlaybackDecoderRuntime {
    pub fn new() -> Self {
        Self {
            speaker_decoders: Vec::new(),
        }
    }

    pub fn reset(&mut self) {
        self.speaker_decoders.clear();
    }

    pub fn speaker_decoder_count(&self) -> usize {
        self.speaker_decoders.len()
    }

    pub fn decode_payload(
        &mut self,
        speaker_player_id: NetworkPlayerId,
        payload_format: VoicePayloadFormatDto,
        sample_rate_hz: u32,
        frame_ms: u32,
        payload: &[u8],
    ) -> Result<Vec<f32>, VoiceCodecError> {
        match payload_format {
            VoicePayloadFormatDto::PcmF32Le => decode_pcm_f32_le(payload)
                .map_err(|error| VoiceCodecError::PcmDecodeFailed(error.to_string())),
            VoicePayloadFormatDto::PcmI16Le => decode_pcm_i16_le(payload)
                .map_err(|error| VoiceCodecError::PcmDecodeFailed(error.to_string())),
            VoicePayloadFormatDto::Opus => self.decode_opus_payload(
                speaker_player_id,
                sample_rate_hz,
                frame_ms,
                payload,
            ),
        }
    }

    fn decode_opus_payload(
        &mut self,
        speaker_player_id: NetworkPlayerId,
        sample_rate_hz: u32,
        frame_ms: u32,
        payload: &[u8],
    ) -> Result<Vec<f32>, VoiceCodecError> {
        let config = VoiceCodecConfig {
            sample_rate_hz,
            frame_ms,
            ..VoiceCodecConfig::opus_default()
        };

        let decoder = self.decoder_for_speaker_mut(speaker_player_id, config)?;

        let encoded = VoiceCodecFrame {
            kind: VoiceCodecKind::Opus,
            sample_rate_hz,
            frame_ms,
            payload: payload.to_vec(),
        };

        let decoded = decoder.decode_frame(&encoded)?;
        Ok(decoded.samples)
    }

    fn decoder_for_speaker_mut(
        &mut self,
        speaker_player_id: NetworkPlayerId,
        config: VoiceCodecConfig,
    ) -> Result<&mut VoiceCodecDecoder, VoiceCodecError> {
        if let Some(index) = self
            .speaker_decoders
            .iter()
            .position(|state| state.speaker_player_id == speaker_player_id)
        {
            return Ok(&mut self.speaker_decoders[index].decoder);
        }

        let decoder = VoiceCodecDecoder::opus(config)?;

        self.speaker_decoders.push(VoiceSpeakerDecoderState {
            speaker_player_id,
            decoder,
        });

        let index = self.speaker_decoders.len() - 1;
        Ok(&mut self.speaker_decoders[index].decoder)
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

    fn sine_frame() -> VoiceAudioFrame {
        let samples = (0..SUPPORTED_VOICE_CODEC_FRAME_SAMPLES)
            .map(|index| {
                let t = index as f32 / SUPPORTED_VOICE_CODEC_SAMPLE_RATE_HZ as f32;
                (std::f32::consts::TAU * 440.0 * t).sin() * 0.25
            })
            .collect::<Vec<_>>();

        VoiceAudioFrame::new(samples, SUPPORTED_VOICE_CODEC_SAMPLE_RATE_HZ)
    }

    fn quiet_voice_like_frame() -> VoiceAudioFrame {
        let samples = (0..SUPPORTED_VOICE_CODEC_FRAME_SAMPLES)
            .map(|index| {
                let t = index as f32 / SUPPORTED_VOICE_CODEC_SAMPLE_RATE_HZ as f32;
                let base = (std::f32::consts::TAU * 160.0 * t).sin() * 0.10;
                let overtone = (std::f32::consts::TAU * 320.0 * t).sin() * 0.03;
                base + overtone
            })
            .collect::<Vec<_>>();

        VoiceAudioFrame::new(samples, SUPPORTED_VOICE_CODEC_SAMPLE_RATE_HZ)
    }

    #[test]
    fn expected_sample_count_matches_twenty_ms_at_48khz() {
        assert_eq!(
            expected_voice_codec_sample_count(48_000, 20),
            SUPPORTED_VOICE_CODEC_FRAME_SAMPLES
        );
    }

    #[test]
    fn default_opus_config_targets_current_voice_frame_shape() {
        let config = VoiceCodecConfig::opus_default();

        assert_eq!(config.sample_rate_hz, 48_000);
        assert_eq!(config.frame_ms, 20);
        assert_eq!(config.expected_sample_count(), 960);
        assert_eq!(config.opus_bitrate_bps, DEFAULT_OPUS_BITRATE_BPS);
        assert_eq!(config.opus_max_packet_bytes, DEFAULT_OPUS_MAX_PACKET_BYTES);
    }

    #[test]
    fn pcm_i16_encoder_produces_expected_payload_size() {
        let frame = sine_frame();
        let mut encoder = VoiceCodecEncoder::pcm_i16_default();

        let encoded = encoder
            .encode_frame(&frame)
            .expect("PCM encode should succeed");

        assert_eq!(encoded.kind, VoiceCodecKind::PcmI16Le);
        assert_eq!(encoded.sample_rate_hz, 48_000);
        assert_eq!(encoded.frame_ms, 20);
        assert_eq!(encoded.payload.len(), 1_920);
    }

    #[test]
    fn pcm_i16_decoder_round_trips_samples_approximately() {
        let frame = VoiceAudioFrame::new(vec![0.5, -0.25], 48_000);
        let encoded = VoiceCodecFrame {
            kind: VoiceCodecKind::PcmI16Le,
            sample_rate_hz: 48_000,
            frame_ms: 20,
            payload: encode_pcm_i16_le(&frame.samples),
        };

        let mut decoder = VoiceCodecDecoder::pcm_i16_default();
        let decoded = decoder
            .decode_frame(&encoded)
            .expect("PCM decode should succeed");

        assert_eq!(decoded.sample_rate_hz, 48_000);
        assert_eq!(decoded.samples.len(), 2);
        assert_close(decoded.samples[0], 0.5);
        assert_close(decoded.samples[1], -0.25);
    }

    #[test]
    fn opus_encoder_creates_smaller_payload_than_pcm_i16() {
        let frame = quiet_voice_like_frame();

        let mut encoder = VoiceCodecEncoder::opus_default()
            .expect("Opus encoder should be available");

        let encoded = encoder
            .encode_frame(&frame)
            .expect("Opus encode should succeed");

        assert_eq!(encoded.kind, VoiceCodecKind::Opus);
        assert_eq!(encoded.sample_rate_hz, 48_000);
        assert_eq!(encoded.frame_ms, 20);
        assert!(!encoded.payload.is_empty());
        assert!(
            encoded.payload.len() < 1_920,
            "Opus payload should be smaller than PCM i16; got {} bytes",
            encoded.payload.len()
        );
    }

    #[test]
    fn opus_encoder_decoder_roundtrip_returns_twenty_ms_mono_frame() {
        let frame = quiet_voice_like_frame();

        let mut encoder = VoiceCodecEncoder::opus_default()
            .expect("Opus encoder should be available");
        let mut decoder = VoiceCodecDecoder::opus_default()
            .expect("Opus decoder should be available");

        let encoded = encoder
            .encode_frame(&frame)
            .expect("Opus encode should succeed");
        let decoded = decoder
            .decode_frame(&encoded)
            .expect("Opus decode should succeed");

        assert_eq!(decoded.sample_rate_hz, 48_000);
        assert_eq!(decoded.samples.len(), 960);
        assert!(
            decoded.samples.iter().any(|sample| sample.abs() > 0.0001),
            "decoded Opus frame should contain non-silent audio"
        );
    }

    #[test]
    fn opus_decoder_rejects_empty_payload_safely() {
        let mut decoder = VoiceCodecDecoder::opus_default()
            .expect("Opus decoder should be available");

        let encoded = VoiceCodecFrame {
            kind: VoiceCodecKind::Opus,
            sample_rate_hz: 48_000,
            frame_ms: 20,
            payload: Vec::new(),
        };

        let error = decoder
            .decode_frame(&encoded)
            .expect_err("empty Opus payload should fail safely");

        assert_eq!(error, VoiceCodecError::EmptyOpusPayload);
    }

    #[test]
    fn opus_encoder_rejects_wrong_sample_rate() {
        let mut encoder = VoiceCodecEncoder::opus_default()
            .expect("Opus encoder should be available");

        let frame = VoiceAudioFrame::new(vec![0.0; 960], 44_100);

        let error = encoder
            .encode_frame(&frame)
            .expect_err("wrong sample rate should be rejected");

        assert_eq!(
            error,
            VoiceCodecError::UnsupportedSampleRate {
                actual_hz: 44_100,
                expected_hz: 48_000,
            }
        );
    }

    #[test]
    fn opus_encoder_rejects_wrong_frame_sample_count() {
        let mut encoder = VoiceCodecEncoder::opus_default()
            .expect("Opus encoder should be available");

        let frame = VoiceAudioFrame::new(vec![0.0; 480], 48_000);

        let error = encoder
            .encode_frame(&frame)
            .expect_err("wrong sample count should be rejected");

        assert_eq!(
            error,
            VoiceCodecError::UnsupportedSampleCount {
                actual_samples: 480,
                expected_samples: 960,
            }
        );
    }

    #[test]
    fn unsupported_codec_config_rejects_non_twenty_ms_frame() {
        let config = VoiceCodecConfig {
            frame_ms: 10,
            ..VoiceCodecConfig::opus_default()
        };

        let error = match VoiceCodecEncoder::opus(config) {
            Ok(_) => panic!("unsupported frame duration should fail"),
            Err(error) => error,
        };

        assert_eq!(
            error,
            VoiceCodecError::UnsupportedFrameMs {
                actual_ms: 10,
                expected_ms: 20,
            }
        );
    }

    #[test]
    fn conversion_helpers_clamp_safely() {
        assert_eq!(f32_to_i16(2.0), i16::MAX);
        assert_eq!(f32_to_i16(-2.0), i16::MIN);
        assert_eq!(i16_to_f32(i16::MIN), -1.0);
        assert_close(i16_to_f32(0), 0.0);
    }

    #[test]
    fn payload_format_mapping_maps_opus() {
        assert_eq!(
            voice_payload_format_from_codec_kind(VoiceCodecKind::Opus),
            VoicePayloadFormatDto::Opus
        );
        assert_eq!(
            voice_codec_kind_from_payload_format(VoicePayloadFormatDto::Opus),
            Some(VoiceCodecKind::Opus)
        );
    }

    #[test]
    fn playback_decoder_runtime_decodes_pcm_i16_without_speaker_state() {
        let mut runtime = VoicePlaybackDecoderRuntime::default();
        let payload = encode_pcm_i16_le(&[0.5, -0.25]);

        let decoded = runtime
            .decode_payload(
                NetworkPlayerId::new(2),
                VoicePayloadFormatDto::PcmI16Le,
                48_000,
                20,
                &payload,
            )
            .expect("PCM i16 decode should succeed");

        assert_eq!(decoded.len(), 2);
        assert_close(decoded[0], 0.5);
        assert_close(decoded[1], -0.25);
        assert_eq!(runtime.speaker_decoder_count(), 0);
    }

    #[test]
    fn playback_decoder_runtime_keeps_one_opus_decoder_per_speaker() {
        let frame = quiet_voice_like_frame();

        let mut encoder = VoiceCodecEncoder::opus_default()
            .expect("Opus encoder should be available");
        let encoded = encoder
            .encode_frame(&frame)
            .expect("Opus encode should succeed");

        let mut runtime = VoicePlaybackDecoderRuntime::default();

        let decoded = runtime
            .decode_payload(
                NetworkPlayerId::new(2),
                VoicePayloadFormatDto::Opus,
                encoded.sample_rate_hz,
                encoded.frame_ms,
                &encoded.payload,
            )
            .expect("Opus decode should succeed");

        assert_eq!(decoded.len(), 960);
        assert_eq!(runtime.speaker_decoder_count(), 1);

        let decoded_again = runtime
            .decode_payload(
                NetworkPlayerId::new(2),
                VoicePayloadFormatDto::Opus,
                encoded.sample_rate_hz,
                encoded.frame_ms,
                &encoded.payload,
            )
            .expect("second Opus decode should succeed");

        assert_eq!(decoded_again.len(), 960);
        assert_eq!(runtime.speaker_decoder_count(), 1);
    }

    #[test]
    fn encode_voice_report_with_encoder_returns_opus_frame() {
        let frame = quiet_voice_like_frame();
        let payload = encode_pcm_i16_le(&frame.samples);

        let report = VoiceDebugFrameReport {
            activity: frame.activity(),
            payload_len: payload.len(),
            payload,
            frame,
        };

        let mut encoder = VoiceCodecEncoder::opus_default()
            .expect("Opus encoder should be available");

        let encoded = encode_voice_report_with_encoder(&mut encoder, &report)
            .expect("report should encode as Opus");

        assert_eq!(encoded.kind, VoiceCodecKind::Opus);
        assert_eq!(encoded.sample_rate_hz, 48_000);
        assert_eq!(encoded.frame_ms, 20);
        assert!(!encoded.payload.is_empty());
        assert!(encoded.payload.len() < 1_920);
    }
}
use crate::audio::voice_io::{
    apply_gain,
    decode_pcm_f32_le,
    decode_pcm_i16_le,
    last_sample,
    smooth_frame_start_from_previous_sample,
    VoiceAudioFrame,
    VoicePayloadDecodeError,
    VoicePlaybackQueue,
    VoiceSmoothingConfig,
    DEFAULT_VOICE_FRAME_MS,
    DEFAULT_VOICE_SAMPLE_RATE_HZ,
};
use crate::network::dto::VoicePayloadFormatDto;
use crate::network::ids::{
    NetworkMessageSequence,
    NetworkPlayerId,
};

use super::context::VoiceGameContext;
use super::codec::{
    VoiceCodecError,
    VoicePlaybackDecoderRuntime,
};
use super::runtime::{
    VoicePlayoutItem,
    VoiceRuntime,
    DEFAULT_VOICE_JITTER_MISSING_PACKET_GRACE_SECONDS,
    DEFAULT_VOICE_JITTER_TARGET_DELAY_SECONDS,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoicePlaybackConcealmentKind {
    None,
    DecayedPreviousFrame,
    SilenceFallback,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct VoicePlaybackSpeakerSmoothingState {
    speaker_player_id: NetworkPlayerId,
    previous_output_sample: Option<f32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VoicePlaybackSmoother {
    speaker_states: Vec<VoicePlaybackSpeakerSmoothingState>,
    config: VoiceSmoothingConfig,
}

impl VoicePlaybackSmoother {
    pub fn new(config: VoiceSmoothingConfig) -> Self {
        Self {
            speaker_states: Vec::new(),
            config,
        }
    }

    pub fn reset(&mut self) {
        self.speaker_states.clear();
    }

    pub fn speaker_state_count(&self) -> usize {
        self.speaker_states.len()
    }

    pub fn process_frame(
        &mut self,
        speaker_player_id: NetworkPlayerId,
        sample_rate_hz: u32,
        mut samples: Vec<f32>,
    ) -> Vec<f32> {
        let previous_output_sample = self.previous_output_sample_for_speaker(speaker_player_id);

        if let Some(previous_output_sample) = previous_output_sample {
            let ramp_samples = self.config.ramp_sample_count(sample_rate_hz);
            smooth_frame_start_from_previous_sample(
                &mut samples,
                previous_output_sample,
                ramp_samples,
            );
        }

        if let Some(last_sample) = last_sample(&samples) {
            self.set_previous_output_sample_for_speaker(speaker_player_id, last_sample);
        }

        samples
    }

    fn previous_output_sample_for_speaker(
        &self,
        speaker_player_id: NetworkPlayerId,
    ) -> Option<f32> {
        self.speaker_states
            .iter()
            .find(|state| state.speaker_player_id == speaker_player_id)
            .and_then(|state| state.previous_output_sample)
    }

    fn set_previous_output_sample_for_speaker(
        &mut self,
        speaker_player_id: NetworkPlayerId,
        previous_output_sample: f32,
    ) {
        if let Some(state) = self
            .speaker_states
            .iter_mut()
            .find(|state| state.speaker_player_id == speaker_player_id)
        {
            state.previous_output_sample = Some(previous_output_sample);
            return;
        }

        self.speaker_states.push(VoicePlaybackSpeakerSmoothingState {
            speaker_player_id,
            previous_output_sample: Some(previous_output_sample),
        });
    }
}

impl Default for VoicePlaybackSmoother {
    fn default() -> Self {
        Self::new(VoiceSmoothingConfig::default())
    }
}

#[derive(Debug, Clone, PartialEq)]
struct VoicePlaybackConcealerSpeakerState {
    speaker_player_id: NetworkPlayerId,
    last_good_samples: Vec<f32>,
    last_good_sample_rate_hz: u32,
    last_good_frame_ms: u32,
    consecutive_concealments: usize,
}

impl VoicePlaybackConcealerSpeakerState {
    fn new(
        speaker_player_id: NetworkPlayerId,
        samples: Vec<f32>,
        sample_rate_hz: u32,
        frame_ms: u32,
    ) -> Self {
        Self {
            speaker_player_id,
            last_good_samples: samples,
            last_good_sample_rate_hz: sample_rate_hz,
            last_good_frame_ms: frame_ms,
            consecutive_concealments: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct VoicePlaybackConcealer {
    speaker_states: Vec<VoicePlaybackConcealerSpeakerState>,
}

impl VoicePlaybackConcealer {
    pub fn new() -> Self {
        Self {
            speaker_states: Vec::new(),
        }
    }

    pub fn reset(&mut self) {
        self.speaker_states.clear();
    }

    pub fn speaker_state_count(&self) -> usize {
        self.speaker_states.len()
    }

    pub fn record_good_frame(
        &mut self,
        speaker_player_id: NetworkPlayerId,
        samples: &[f32],
        sample_rate_hz: u32,
        frame_ms: u32,
    ) {
        let clamped_samples = samples
            .iter()
            .copied()
            .map(clamp_voice_sample)
            .collect::<Vec<_>>();

        if let Some(state) = self
            .speaker_states
            .iter_mut()
            .find(|state| state.speaker_player_id == speaker_player_id)
        {
            state.last_good_samples = clamped_samples;
            state.last_good_sample_rate_hz = sample_rate_hz;
            state.last_good_frame_ms = frame_ms;
            state.consecutive_concealments = 0;
            return;
        }

        self.speaker_states.push(VoicePlaybackConcealerSpeakerState::new(
            speaker_player_id,
            clamped_samples,
            sample_rate_hz,
            frame_ms,
        ));
    }

    pub fn conceal_missing_frame(
        &mut self,
        speaker_player_id: NetworkPlayerId,
    ) -> ConcealedVoiceFrame {
        let Some(state) = self
            .speaker_states
            .iter_mut()
            .find(|state| state.speaker_player_id == speaker_player_id)
        else {
            return ConcealedVoiceFrame::silence();
        };

        if state.last_good_samples.is_empty() {
            state.consecutive_concealments = state.consecutive_concealments.saturating_add(1);
            return ConcealedVoiceFrame::silence();
        }

        let decay = concealment_decay_for_index(state.consecutive_concealments);
        state.consecutive_concealments = state.consecutive_concealments.saturating_add(1);

        if decay <= 0.0 {
            return ConcealedVoiceFrame {
                samples: vec![0.0; state.last_good_samples.len()],
                sample_rate_hz: state.last_good_sample_rate_hz,
                frame_ms: state.last_good_frame_ms,
                kind: VoicePlaybackConcealmentKind::DecayedPreviousFrame,
            };
        }

        let samples = state
            .last_good_samples
            .iter()
            .copied()
            .map(|sample| clamp_voice_sample(sample * decay))
            .collect::<Vec<_>>();

        ConcealedVoiceFrame {
            samples,
            sample_rate_hz: state.last_good_sample_rate_hz,
            frame_ms: state.last_good_frame_ms,
            kind: VoicePlaybackConcealmentKind::DecayedPreviousFrame,
        }
    }
}

impl Default for VoicePlaybackConcealer {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ConcealedVoiceFrame {
    pub samples: Vec<f32>,
    pub sample_rate_hz: u32,
    pub frame_ms: u32,
    pub kind: VoicePlaybackConcealmentKind,
}

impl ConcealedVoiceFrame {
    fn silence() -> Self {
        Self {
            samples: vec![0.0; default_voice_frame_sample_count()],
            sample_rate_hz: DEFAULT_VOICE_SAMPLE_RATE_HZ,
            frame_ms: DEFAULT_VOICE_FRAME_MS,
            kind: VoicePlaybackConcealmentKind::SilenceFallback,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoicePlaybackQueueDrainError {
    DecodeFailed(VoicePayloadDecodeError),
    CodecFailed(VoiceCodecError),
}

impl std::fmt::Display for VoicePlaybackQueueDrainError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DecodeFailed(error) => write!(f, "{}", error),
            Self::CodecFailed(error) => write!(f, "{}", error),
        }
    }
}

impl std::error::Error for VoicePlaybackQueueDrainError {}

#[derive(Debug, Clone, PartialEq)]
pub struct VoicePlaybackQueueDrainReport {
    pub speaker_player_id: NetworkPlayerId,
    pub sequence: NetworkMessageSequence,
    pub voice_frame_sequence: u32,
    pub context: VoiceGameContext,
    pub route_gain: f32,
    pub payload_format: VoicePayloadFormatDto,
    pub sample_rate_hz: u32,
    pub frame_ms: u32,
    pub payload_len: usize,
    pub decoded_sample_count: usize,
    pub queued: bool,
    pub concealed: bool,
    pub concealment_kind: VoicePlaybackConcealmentKind,
    pub queue_len_after: usize,
    pub error: Option<VoicePlaybackQueueDrainError>,
}

pub fn drain_runtime_packets_to_playback_queue(
    runtime: &mut VoiceRuntime,
    playback_queue: &mut VoicePlaybackQueue,
    now_seconds: f32,
) -> Vec<VoicePlaybackQueueDrainReport> {
    let mut smoother = VoicePlaybackSmoother::default();
    let mut concealer = VoicePlaybackConcealer::default();
    let mut decoder_runtime = VoicePlaybackDecoderRuntime::default();

    drain_runtime_packets_to_playback_queue_with_smoother_concealer_and_decoder(
        runtime,
        playback_queue,
        &mut smoother,
        &mut concealer,
        &mut decoder_runtime,
        now_seconds,
    )
}

pub fn drain_runtime_packets_to_playback_queue_with_smoother(
    runtime: &mut VoiceRuntime,
    playback_queue: &mut VoicePlaybackQueue,
    smoother: &mut VoicePlaybackSmoother,
    now_seconds: f32,
) -> Vec<VoicePlaybackQueueDrainReport> {
    let mut concealer = VoicePlaybackConcealer::default();
    let mut decoder_runtime = VoicePlaybackDecoderRuntime::default();

    drain_runtime_packets_to_playback_queue_with_smoother_concealer_and_decoder(
        runtime,
        playback_queue,
        smoother,
        &mut concealer,
        &mut decoder_runtime,
        now_seconds,
    )
}

pub fn drain_runtime_packets_to_playback_queue_with_smoother_and_concealer(
    runtime: &mut VoiceRuntime,
    playback_queue: &mut VoicePlaybackQueue,
    smoother: &mut VoicePlaybackSmoother,
    concealer: &mut VoicePlaybackConcealer,
    now_seconds: f32,
) -> Vec<VoicePlaybackQueueDrainReport> {
    let mut decoder_runtime = VoicePlaybackDecoderRuntime::default();

    drain_runtime_packets_to_playback_queue_with_smoother_concealer_and_decoder(
        runtime,
        playback_queue,
        smoother,
        concealer,
        &mut decoder_runtime,
        now_seconds,
    )
}

pub fn drain_runtime_packets_to_playback_queue_with_smoother_concealer_and_decoder(
    runtime: &mut VoiceRuntime,
    playback_queue: &mut VoicePlaybackQueue,
    smoother: &mut VoicePlaybackSmoother,
    concealer: &mut VoicePlaybackConcealer,
    decoder_runtime: &mut VoicePlaybackDecoderRuntime,
    now_seconds: f32,
) -> Vec<VoicePlaybackQueueDrainReport> {
    let (items, jitter_summaries) = runtime.take_playout_ready_items(now_seconds);

    for summary in jitter_summaries {
        if summary.released > 0 || summary.concealed > 0 || summary.buffered_after > 0 {
            println!(
                "[VOICE JITTER] speaker={} buffered_before={} released={} concealed={} buffered_after={} target_delay_ms={} missing_grace_ms={} waiting_for_voice_seq={:?}",
                summary.speaker_player_id.value(),
                summary.buffered_before,
                summary.released,
                summary.concealed,
                summary.buffered_after,
                (DEFAULT_VOICE_JITTER_TARGET_DELAY_SECONDS * 1000.0).round() as u32,
                (DEFAULT_VOICE_JITTER_MISSING_PACKET_GRACE_SECONDS * 1000.0).round() as u32,
                summary.waiting_for_voice_frame_sequence
            );
        }
    }

    let mut reports = Vec::with_capacity(items.len());

    for item in items {
        match item {
            VoicePlayoutItem::Packet(packet) => {
                let payload_len = packet.payload.len();
                let context = packet.route_metadata.context;
                let route_gain = packet.route_metadata.gain;

                match decode_voice_payload_for_packet(
                    decoder_runtime,
                    packet.speaker_player_id,
                    packet.payload_format,
                    packet.sample_rate_hz,
                    packet.frame_ms,
                    &packet.payload,
                ) {
                    Ok(decoded_samples) => {
                        let decoded_sample_count = decoded_samples.len();
                        let attenuated_samples = apply_gain(&decoded_samples, route_gain);
                        let smoothed_samples = smoother.process_frame(
                            packet.speaker_player_id,
                            packet.sample_rate_hz,
                            attenuated_samples,
                        );

                        concealer.record_good_frame(
                            packet.speaker_player_id,
                            &smoothed_samples,
                            packet.sample_rate_hz,
                            packet.frame_ms,
                        );

                        playback_queue.push(VoiceAudioFrame::new(
                            smoothed_samples,
                            packet.sample_rate_hz,
                        ));

                        reports.push(VoicePlaybackQueueDrainReport {
                            speaker_player_id: packet.speaker_player_id,
                            sequence: packet.sequence,
                            voice_frame_sequence: packet.voice_frame_sequence,
                            context,
                            route_gain,
                            payload_format: packet.payload_format,
                            sample_rate_hz: packet.sample_rate_hz,
                            frame_ms: packet.frame_ms,
                            payload_len,
                            decoded_sample_count,
                            queued: true,
                            concealed: false,
                            concealment_kind: VoicePlaybackConcealmentKind::None,
                            queue_len_after: playback_queue.len(),
                            error: None,
                        });
                    }
                    Err(error) => {
                        reports.push(VoicePlaybackQueueDrainReport {
                            speaker_player_id: packet.speaker_player_id,
                            sequence: packet.sequence,
                            voice_frame_sequence: packet.voice_frame_sequence,
                            context,
                            route_gain,
                            payload_format: packet.payload_format,
                            sample_rate_hz: packet.sample_rate_hz,
                            frame_ms: packet.frame_ms,
                            payload_len,
                            decoded_sample_count: 0,
                            queued: false,
                            concealed: false,
                            concealment_kind: VoicePlaybackConcealmentKind::None,
                            queue_len_after: playback_queue.len(),
                            error: Some(error),
                        });
                    }
                }
            }
            VoicePlayoutItem::ConcealedSilence {
                speaker_player_id,
                sequence,
                voice_frame_sequence,
                context,
            } => {
                let concealed_frame = concealer.conceal_missing_frame(speaker_player_id);
                let decoded_sample_count = concealed_frame.samples.len();
                let concealment_kind = concealed_frame.kind;
                let sample_rate_hz = concealed_frame.sample_rate_hz;
                let frame_ms = concealed_frame.frame_ms;

                let smoothed_samples = smoother.process_frame(
                    speaker_player_id,
                    sample_rate_hz,
                    concealed_frame.samples,
                );

                playback_queue.push(VoiceAudioFrame::new(
                    smoothed_samples,
                    sample_rate_hz,
                ));

                reports.push(VoicePlaybackQueueDrainReport {
                    speaker_player_id,
                    sequence,
                    voice_frame_sequence,
                    context,
                    route_gain: if concealment_kind
                        == VoicePlaybackConcealmentKind::DecayedPreviousFrame
                    {
                        1.0
                    } else {
                        0.0
                    },
                    payload_format: VoicePayloadFormatDto::PcmI16Le,
                    sample_rate_hz,
                    frame_ms,
                    payload_len: 0,
                    decoded_sample_count,
                    queued: true,
                    concealed: true,
                    concealment_kind,
                    queue_len_after: playback_queue.len(),
                    error: None,
                });
            }
        }
    }

    reports
}

fn decode_voice_payload_for_packet(
    decoder_runtime: &mut VoicePlaybackDecoderRuntime,
    speaker_player_id: NetworkPlayerId,
    payload_format: VoicePayloadFormatDto,
    sample_rate_hz: u32,
    frame_ms: u32,
    payload: &[u8],
) -> Result<Vec<f32>, VoicePlaybackQueueDrainError> {
    match payload_format {
        VoicePayloadFormatDto::PcmF32Le | VoicePayloadFormatDto::PcmI16Le => {
            decode_voice_payload(payload_format, payload)
                .map_err(VoicePlaybackQueueDrainError::DecodeFailed)
        }
        VoicePayloadFormatDto::Opus => decoder_runtime
            .decode_payload(
                speaker_player_id,
                payload_format,
                sample_rate_hz,
                frame_ms,
                payload,
            )
            .map_err(VoicePlaybackQueueDrainError::CodecFailed),
    }
}

fn decode_voice_payload(
    payload_format: VoicePayloadFormatDto,
    payload: &[u8],
) -> Result<Vec<f32>, VoicePayloadDecodeError> {
    match payload_format {
        VoicePayloadFormatDto::PcmF32Le => decode_pcm_f32_le(payload),
        VoicePayloadFormatDto::PcmI16Le => decode_pcm_i16_le(payload),
        VoicePayloadFormatDto::Opus => unreachable!("Opus payloads are decoded by VoicePlaybackDecoderRuntime"),
    }
}

fn default_voice_frame_sample_count() -> usize {
    ((DEFAULT_VOICE_SAMPLE_RATE_HZ as u64 * DEFAULT_VOICE_FRAME_MS as u64) / 1_000).max(1)
        as usize
}

fn concealment_decay_for_index(index: usize) -> f32 {
    match index {
        0 => 0.65,
        1 => 0.35,
        2 => 0.18,
        3 => 0.09,
        4 => 0.04,
        _ => 0.0,
    }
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
    use crate::audio::voice_io::{
        encode_pcm_f32_le,
        encode_pcm_i16_le,
    };
    use crate::network::dto::VoicePacketMessage;
    use crate::network::ids::{
        NetworkMessageSequence,
        NetworkPlayerId,
    };
    use crate::network::voice::{
        VoiceCodecEncoder,
        VoicePacketFreshness,
        VoiceRouteMetadata,
    };

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 0.0001,
            "actual={} expected={}",
            actual,
            expected
        );
    }

    fn id(value: u64) -> NetworkPlayerId {
        NetworkPlayerId::new(value)
    }

    fn seq(value: u32) -> NetworkMessageSequence {
        NetworkMessageSequence::new(value)
    }

    fn disabled_smoother() -> VoicePlaybackSmoother {
        VoicePlaybackSmoother::new(VoiceSmoothingConfig::disabled())
    }

    fn voice_message_with_payload(
        speaker: u64,
        sequence: u32,
        voice_frame_sequence: u32,
        metadata: Option<VoiceRouteMetadata>,
        payload_format: VoicePayloadFormatDto,
        payload: Vec<u8>,
    ) -> VoicePacketMessage {
        VoicePacketMessage {
            sequence: seq(sequence),
            voice_frame_sequence,
            speaker_player_id: id(speaker),
            route_metadata: metadata.map(VoiceRouteMetadata::to_dto),
            payload_format,
            sample_rate_hz: DEFAULT_VOICE_SAMPLE_RATE_HZ,
            frame_ms: DEFAULT_VOICE_FRAME_MS,
            payload,
        }
    }

    fn voice_message(
        speaker: u64,
        sequence: u32,
        voice_frame_sequence: u32,
        metadata: Option<VoiceRouteMetadata>,
    ) -> VoicePacketMessage {
        voice_message_with_payload(
            speaker,
            sequence,
            voice_frame_sequence,
            metadata,
            VoicePayloadFormatDto::PcmI16Le,
            encode_pcm_i16_le(&[0.5, -0.25]),
        )
    }

    #[test]
    fn concealer_falls_back_to_silence_without_previous_frame() {
        let mut concealer = VoicePlaybackConcealer::default();

        let concealed = concealer.conceal_missing_frame(id(1));

        assert_eq!(
            concealed.kind,
            VoicePlaybackConcealmentKind::SilenceFallback
        );
        assert_eq!(concealed.sample_rate_hz, DEFAULT_VOICE_SAMPLE_RATE_HZ);
        assert_eq!(concealed.frame_ms, DEFAULT_VOICE_FRAME_MS);
        assert_eq!(concealed.samples.len(), 960);
        assert!(concealed.samples.iter().all(|sample| *sample == 0.0));
    }

    #[test]
    fn concealer_uses_decayed_previous_frame_for_first_missing_frame() {
        let mut concealer = VoicePlaybackConcealer::default();

        concealer.record_good_frame(id(1), &[0.5, -0.5], 48_000, 20);
        let concealed = concealer.conceal_missing_frame(id(1));

        assert_eq!(
            concealed.kind,
            VoicePlaybackConcealmentKind::DecayedPreviousFrame
        );
        assert_eq!(concealed.samples.len(), 2);
        assert_close(concealed.samples[0], 0.325);
        assert_close(concealed.samples[1], -0.325);
    }

    #[test]
    fn concealer_progressively_decays_repeated_missing_frames() {
        let mut concealer = VoicePlaybackConcealer::default();

        concealer.record_good_frame(id(1), &[1.0], 48_000, 20);

        let first = concealer.conceal_missing_frame(id(1));
        let second = concealer.conceal_missing_frame(id(1));
        let third = concealer.conceal_missing_frame(id(1));

        assert_close(first.samples[0], 0.65);
        assert_close(second.samples[0], 0.35);
        assert_close(third.samples[0], 0.18);
    }

    #[test]
    fn concealer_resets_decay_after_good_frame() {
        let mut concealer = VoicePlaybackConcealer::default();

        concealer.record_good_frame(id(1), &[1.0], 48_000, 20);
        let first = concealer.conceal_missing_frame(id(1));
        let second = concealer.conceal_missing_frame(id(1));

        concealer.record_good_frame(id(1), &[0.5], 48_000, 20);
        let after_good = concealer.conceal_missing_frame(id(1));

        assert_close(first.samples[0], 0.65);
        assert_close(second.samples[0], 0.35);
        assert_close(after_good.samples[0], 0.325);
    }

    #[test]
    fn smoother_tracks_speakers_independently() {
        let mut smoother = VoicePlaybackSmoother::default();

        let first = smoother.process_frame(id(1), 1_000, vec![1.0, 1.0]);
        let second = smoother.process_frame(id(2), 1_000, vec![-1.0, -1.0]);
        let third = smoother.process_frame(id(1), 1_000, vec![0.0, 0.0]);

        assert_eq!(first, vec![1.0, 1.0]);
        assert_eq!(second, vec![-1.0, -1.0]);
        assert!(third[0] > 0.0);
        assert_eq!(smoother.speaker_state_count(), 2);
    }

    #[test]
    fn smoother_can_reset_state() {
        let mut smoother = VoicePlaybackSmoother::default();

        smoother.process_frame(id(1), 48_000, vec![0.5, 0.5]);
        assert_eq!(smoother.speaker_state_count(), 1);

        smoother.reset();
        assert_eq!(smoother.speaker_state_count(), 0);
    }

    #[test]
    fn drain_playback_pcm_i16_gain_one_preserves_first_unsmoothed_frame_samples_approximately() {
        let mut runtime = VoiceRuntime::with_full_jitter_settings(10, 10.0, 0.0, 0.0);
        let mut playback_queue = VoicePlaybackQueue::new(8);
        let mut smoother = disabled_smoother();
        let mut concealer = VoicePlaybackConcealer::default();
        let metadata = VoiceRouteMetadata::new(1.0, VoiceGameContext::Lobby);
        let payload = encode_pcm_i16_le(&[0.5, -0.25]);

        runtime.record_incoming_packet(
            voice_message_with_payload(
                2,
                1,
                1,
                Some(metadata),
                VoicePayloadFormatDto::PcmI16Le,
                payload,
            ),
            1.0,
        );

        let reports = drain_runtime_packets_to_playback_queue_with_smoother_and_concealer(
            &mut runtime,
            &mut playback_queue,
            &mut smoother,
            &mut concealer,
            1.0,
        );

        assert_eq!(reports.len(), 1);
        assert!(reports[0].queued);
        assert!(!reports[0].concealed);
        assert_eq!(reports[0].concealment_kind, VoicePlaybackConcealmentKind::None);
        assert_eq!(reports[0].sequence, seq(1));
        assert_eq!(reports[0].voice_frame_sequence, 1);
        assert_eq!(reports[0].payload_format, VoicePayloadFormatDto::PcmI16Le);
        assert_eq!(reports[0].sample_rate_hz, DEFAULT_VOICE_SAMPLE_RATE_HZ);
        assert_eq!(reports[0].frame_ms, DEFAULT_VOICE_FRAME_MS);
        assert_eq!(reports[0].decoded_sample_count, 2);

        let frame = playback_queue.pop().expect("frame should be queued");
        assert_close(frame.samples[0], 0.5);
        assert_close(frame.samples[1], -0.25);
        assert_eq!(frame.sample_rate_hz, DEFAULT_VOICE_SAMPLE_RATE_HZ);
        assert_eq!(concealer.speaker_state_count(), 1);
    }

    #[test]
    fn drain_playback_pcm_i16_gain_half_attenuates_samples() {
        let mut runtime = VoiceRuntime::with_full_jitter_settings(10, 10.0, 0.0, 0.0);
        let mut playback_queue = VoicePlaybackQueue::new(8);
        let mut smoother = disabled_smoother();
        let mut concealer = VoicePlaybackConcealer::default();
        let metadata = VoiceRouteMetadata::new(0.5, VoiceGameContext::MatchPlaying);
        let payload = encode_pcm_i16_le(&[0.8, -0.4]);

        runtime.record_incoming_packet(
            voice_message_with_payload(
                2,
                1,
                1,
                Some(metadata),
                VoicePayloadFormatDto::PcmI16Le,
                payload,
            ),
            1.0,
        );

        let reports = drain_runtime_packets_to_playback_queue_with_smoother_and_concealer(
            &mut runtime,
            &mut playback_queue,
            &mut smoother,
            &mut concealer,
            1.0,
        );

        assert_eq!(reports.len(), 1);
        assert!(reports[0].queued);
        assert_eq!(reports[0].context, VoiceGameContext::MatchPlaying);
        assert_eq!(reports[0].route_gain, 0.5);

        let frame = playback_queue.pop().expect("frame should be queued");
        assert_close(frame.samples[0], 0.4);
        assert_close(frame.samples[1], -0.2);
    }

    #[test]
    fn drain_playback_explicit_legacy_pcm_f32_payload_still_decodes() {
        let mut runtime = VoiceRuntime::with_full_jitter_settings(10, 10.0, 0.0, 0.0);
        let mut playback_queue = VoicePlaybackQueue::new(8);
        let mut smoother = disabled_smoother();
        let mut concealer = VoicePlaybackConcealer::default();
        let metadata = VoiceRouteMetadata::new(1.0, VoiceGameContext::Lobby);
        let payload = encode_pcm_f32_le(&[0.5, -0.25]);

        runtime.record_incoming_packet(
            voice_message_with_payload(
                2,
                1,
                1,
                Some(metadata),
                VoicePayloadFormatDto::PcmF32Le,
                payload,
            ),
            1.0,
        );

        let reports = drain_runtime_packets_to_playback_queue_with_smoother_and_concealer(
            &mut runtime,
            &mut playback_queue,
            &mut smoother,
            &mut concealer,
            1.0,
        );

        assert_eq!(reports.len(), 1);
        assert!(reports[0].queued);
        assert_eq!(reports[0].payload_format, VoicePayloadFormatDto::PcmF32Le);

        let frame = playback_queue.pop().expect("frame should be queued");
        assert_close(frame.samples[0], 0.5);
        assert_close(frame.samples[1], -0.25);
    }

    #[test]
    fn drain_playback_invalid_i16_payload_reports_decode_failure() {
        let mut runtime = VoiceRuntime::with_full_jitter_settings(10, 10.0, 0.0, 0.0);
        let mut playback_queue = VoicePlaybackQueue::new(8);
        let mut smoother = disabled_smoother();
        let mut concealer = VoicePlaybackConcealer::default();
        let metadata = VoiceRouteMetadata::new(1.0, VoiceGameContext::Lobby);

        runtime.record_incoming_packet(
            voice_message_with_payload(
                2,
                1,
                1,
                Some(metadata),
                VoicePayloadFormatDto::PcmI16Le,
                vec![1, 2, 3],
            ),
            1.0,
        );

        let reports = drain_runtime_packets_to_playback_queue_with_smoother_and_concealer(
            &mut runtime,
            &mut playback_queue,
            &mut smoother,
            &mut concealer,
            1.0,
        );

        assert_eq!(reports.len(), 1);
        assert!(!reports[0].queued);
        assert!(!reports[0].concealed);
        assert_eq!(reports[0].decoded_sample_count, 0);
        assert_eq!(reports[0].queue_len_after, 0);
        assert!(matches!(
            reports[0].error,
            Some(VoicePlaybackQueueDrainError::DecodeFailed(
                VoicePayloadDecodeError::LengthNotMultipleOfTwo { len: 3 }
            ))
        ));
        assert!(playback_queue.is_empty());
    }

    #[test]
    fn drain_playback_missing_metadata_produces_no_reports() {
        let mut runtime = VoiceRuntime::new();
        let mut playback_queue = VoicePlaybackQueue::new(8);
        let mut smoother = disabled_smoother();
        let mut concealer = VoicePlaybackConcealer::default();

        let result = runtime.record_incoming_packet(
            voice_message_with_payload(
                2,
                1,
                1,
                None,
                VoicePayloadFormatDto::PcmI16Le,
                encode_pcm_i16_le(&[0.5]),
            ),
            1.0,
        );

        assert!(!result.queued);

        let reports = drain_runtime_packets_to_playback_queue_with_smoother_and_concealer(
            &mut runtime,
            &mut playback_queue,
            &mut smoother,
            &mut concealer,
            1.0,
        );

        assert!(reports.is_empty());
        assert!(playback_queue.is_empty());
    }

    #[test]
    fn drain_playback_duplicate_voice_frame_does_not_queue_twice() {
        let mut runtime = VoiceRuntime::with_full_jitter_settings(10, 10.0, 0.0, 0.0);
        let mut playback_queue = VoicePlaybackQueue::new(8);
        let mut smoother = disabled_smoother();
        let mut concealer = VoicePlaybackConcealer::default();
        let metadata = VoiceRouteMetadata::new(1.0, VoiceGameContext::Lobby);
        let payload = encode_pcm_i16_le(&[0.5]);

        assert!(runtime
            .record_incoming_packet(
                voice_message_with_payload(
                    2,
                    1,
                    7,
                    Some(metadata),
                    VoicePayloadFormatDto::PcmI16Le,
                    payload.clone(),
                ),
                1.0,
            )
            .queued);

        assert!(!runtime
            .record_incoming_packet(
                voice_message_with_payload(
                    2,
                    99,
                    7,
                    Some(metadata),
                    VoicePayloadFormatDto::PcmI16Le,
                    payload,
                ),
                1.1,
            )
            .queued);

        let reports = drain_runtime_packets_to_playback_queue_with_smoother_and_concealer(
            &mut runtime,
            &mut playback_queue,
            &mut smoother,
            &mut concealer,
            1.0,
        );

        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].voice_frame_sequence, 7);
        assert_eq!(playback_queue.len(), 1);
    }

    #[test]
    fn concealed_missing_voice_frame_uses_decayed_previous_audio() {
        let mut runtime = VoiceRuntime::with_full_jitter_settings(10, 10.0, 0.060, 0.040);
        let mut playback_queue = VoicePlaybackQueue::new(8);
        let mut smoother = disabled_smoother();
        let mut concealer = VoicePlaybackConcealer::default();
        let metadata = VoiceRouteMetadata::new(1.0, VoiceGameContext::Lobby);

        runtime.record_incoming_packet(
            voice_message_with_payload(
                2,
                10,
                10,
                Some(metadata),
                VoicePayloadFormatDto::PcmI16Le,
                encode_pcm_i16_le(&[0.5, -0.5]),
            ),
            1.000,
        );
        runtime.record_incoming_packet(
            voice_message_with_payload(
                2,
                12,
                12,
                Some(metadata),
                VoicePayloadFormatDto::PcmI16Le,
                encode_pcm_i16_le(&[0.25, -0.25]),
            ),
            1.001,
        );

        let reports = drain_runtime_packets_to_playback_queue_with_smoother_and_concealer(
            &mut runtime,
            &mut playback_queue,
            &mut smoother,
            &mut concealer,
            1.120,
        );

        assert_eq!(reports.len(), 3);
        assert_eq!(reports[1].voice_frame_sequence, 11);
        assert!(reports[1].concealed);
        assert_eq!(
            reports[1].concealment_kind,
            VoicePlaybackConcealmentKind::DecayedPreviousFrame
        );
        assert_eq!(playback_queue.len(), 3);

        let first = playback_queue.pop().expect("first real frame should exist");
        let concealed = playback_queue
            .pop()
            .expect("concealed frame should exist");

        assert_close(first.samples[0], 0.5);
        assert_close(first.samples[1], -0.5);
        assert_close(concealed.samples[0], 0.325);
        assert_close(concealed.samples[1], -0.325);
    }

    #[test]
    fn concealed_missing_voice_frame_falls_back_to_silence_without_previous_audio() {
        let mut runtime = VoiceRuntime::with_full_jitter_settings(10, 10.0, 0.060, 0.040);
        let mut playback_queue = VoicePlaybackQueue::new(8);
        let mut smoother = disabled_smoother();
        let mut concealer = VoicePlaybackConcealer::default();

        let concealed = concealer.conceal_missing_frame(id(2));
        playback_queue.push(VoiceAudioFrame::new(
            smoother.process_frame(id(2), concealed.sample_rate_hz, concealed.samples.clone()),
            concealed.sample_rate_hz,
        ));

        assert_eq!(
            concealed.kind,
            VoicePlaybackConcealmentKind::SilenceFallback
        );
        assert_eq!(playback_queue.len(), 1);

        let frame = playback_queue.pop().expect("silence fallback should be queued");
        assert!(frame.samples.iter().all(|sample| *sample == 0.0));

        let reports = drain_runtime_packets_to_playback_queue_with_smoother_and_concealer(
            &mut runtime,
            &mut playback_queue,
            &mut smoother,
            &mut concealer,
            1.120,
        );

        assert!(reports.is_empty());
    }

    #[test]
    fn global_net_sequence_gaps_do_not_create_concealment_reports() {
        let mut runtime = VoiceRuntime::with_full_jitter_settings(10, 10.0, 0.060, 0.040);
        let mut playback_queue = VoicePlaybackQueue::new(8);
        let mut smoother = disabled_smoother();
        let mut concealer = VoicePlaybackConcealer::default();
        let metadata = VoiceRouteMetadata::new(1.0, VoiceGameContext::Lobby);

        runtime.record_incoming_packet(voice_message(2, 10, 1, Some(metadata)), 1.000);
        runtime.record_incoming_packet(voice_message(2, 40, 2, Some(metadata)), 1.001);
        runtime.record_incoming_packet(voice_message(2, 80, 3, Some(metadata)), 1.002);

        let reports = drain_runtime_packets_to_playback_queue_with_smoother_and_concealer(
            &mut runtime,
            &mut playback_queue,
            &mut smoother,
            &mut concealer,
            1.120,
        );

        assert_eq!(reports.len(), 3);
        assert_eq!(
            reports
                .iter()
                .map(|report| report.voice_frame_sequence)
                .collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        assert!(reports.iter().all(|report| !report.concealed));
        assert_eq!(playback_queue.len(), 3);
    }

    #[test]
    fn late_packet_after_concealment_is_rejected_while_buffer_is_active() {
        let mut runtime = VoiceRuntime::with_full_jitter_settings(10, 10.0, 0.060, 0.040);
        let mut playback_queue = VoicePlaybackQueue::new(16);
        let mut smoother = disabled_smoother();
        let mut concealer = VoicePlaybackConcealer::default();
        let metadata = VoiceRouteMetadata::new(1.0, VoiceGameContext::Lobby);

        runtime.record_incoming_packet(voice_message(2, 10, 10, Some(metadata)), 1.000);
        runtime.record_incoming_packet(voice_message(2, 12, 12, Some(metadata)), 1.001);
        runtime.record_incoming_packet(voice_message(2, 20, 20, Some(metadata)), 1.002);

        let reports = drain_runtime_packets_to_playback_queue_with_smoother_and_concealer(
            &mut runtime,
            &mut playback_queue,
            &mut smoother,
            &mut concealer,
            1.120,
        );

        assert_eq!(reports.len(), 8);
        assert_eq!(
            reports
                .iter()
                .map(|report| report.voice_frame_sequence)
                .collect::<Vec<_>>(),
            vec![10, 11, 12, 13, 14, 15, 16, 17]
        );
        assert_eq!(
            reports
                .iter()
                .map(|report| report.concealed)
                .collect::<Vec<_>>(),
            vec![false, true, false, true, true, true, true, true]
        );
        assert_eq!(playback_queue.len(), 8);
        assert_eq!(runtime.total_queued_packets(), 1);

        let late = runtime.record_incoming_packet(
            voice_message(2, 11, 11, Some(metadata)),
            1.150,
        );

        assert_eq!(late.freshness, VoicePacketFreshness::Stale);
        assert!(!late.queued);
        assert_eq!(runtime.total_queued_packets(), 1);
    }

    #[test]
    fn drain_playback_decodes_opus_payload() {
        let mut runtime = VoiceRuntime::with_full_jitter_settings(10, 10.0, 0.0, 0.0);
        let mut playback_queue = VoicePlaybackQueue::new(8);
        let mut smoother = disabled_smoother();
        let mut concealer = VoicePlaybackConcealer::default();
        let mut decoder_runtime = VoicePlaybackDecoderRuntime::default();
        let metadata = VoiceRouteMetadata::new(1.0, VoiceGameContext::Lobby);

        let frame = VoiceAudioFrame::new(vec![0.05; 960], DEFAULT_VOICE_SAMPLE_RATE_HZ);
        let mut encoder = VoiceCodecEncoder::opus_default()
            .expect("Opus encoder should initialize");
        let encoded = encoder
            .encode_frame(&frame)
            .expect("Opus encode should succeed");

        runtime.record_incoming_packet(
            voice_message_with_payload(
                2,
                1,
                1,
                Some(metadata),
                VoicePayloadFormatDto::Opus,
                encoded.payload,
            ),
            1.0,
        );

        let reports = drain_runtime_packets_to_playback_queue_with_smoother_concealer_and_decoder(
            &mut runtime,
            &mut playback_queue,
            &mut smoother,
            &mut concealer,
            &mut decoder_runtime,
            1.0,
        );

        assert_eq!(reports.len(), 1);
        assert!(reports[0].queued);
        assert_eq!(reports[0].payload_format, VoicePayloadFormatDto::Opus);
        assert_eq!(reports[0].decoded_sample_count, 960);
        assert_eq!(playback_queue.len(), 1);
        assert_eq!(decoder_runtime.speaker_decoder_count(), 1);
    }

    #[test]
    fn default_frame_duration_is_still_twenty_ms() {
        assert_eq!(DEFAULT_VOICE_FRAME_MS, 20);
        assert_eq!(default_voice_frame_sample_count(), 960);
    }
}
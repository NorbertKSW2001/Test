use crate::network::dto::{
    VoicePacketMessage,
    VoicePacketRouteMetadataDto,
    VoicePayloadFormatDto,
};
use crate::network::ids::{
    NetworkMessageSequence,
    NetworkPlayerId,
};

use super::context::VoiceGameContext;

pub const MAX_TRACKED_VOICE_SPEAKERS: usize = 128;
pub const DEFAULT_VOICE_JITTER_MAX_LATE_PACKET_WINDOW: u32 = 96;
pub const DEFAULT_VOICE_RECENT_SEQUENCE_HISTORY: usize = 96;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoicePacketFreshness {
    Accepted,
    Duplicate,
    Stale,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SpeakerSequenceState {
    pub(crate) speaker_player_id: NetworkPlayerId,
    pub(crate) highest_voice_frame_sequence: u32,
    pub(crate) recent_voice_frame_sequences: Vec<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VoiceRouteMetadata {
    pub gain: f32,
    pub context: VoiceGameContext,
}

impl VoiceRouteMetadata {
    pub fn new(gain: f32, context: VoiceGameContext) -> Self {
        Self {
            gain: gain.clamp(0.0, 1.0),
            context,
        }
    }

    pub fn to_dto(self) -> VoicePacketRouteMetadataDto {
        VoicePacketRouteMetadataDto {
            route_gain: self.gain,
            context: self.context.to_dto(),
        }
    }

    pub fn from_dto(dto: VoicePacketRouteMetadataDto) -> Self {
        Self::new(dto.route_gain, VoiceGameContext::from_dto(dto.context))
    }
}

pub fn packet_with_route_metadata(
    mut packet: VoicePacketMessage,
    gain: f32,
    context: VoiceGameContext,
) -> VoicePacketMessage {
    packet.route_metadata = Some(VoiceRouteMetadata::new(gain, context).to_dto());
    packet
}

#[derive(Debug, Clone, PartialEq)]
pub struct QueuedVoicePacket {
    pub speaker_player_id: NetworkPlayerId,
    pub sequence: NetworkMessageSequence,
    pub voice_frame_sequence: u32,
    pub route_metadata: VoiceRouteMetadata,
    pub received_time_seconds: f32,
    pub payload_format: VoicePayloadFormatDto,
    pub sample_rate_hz: u32,
    pub frame_ms: u32,
    pub payload: Vec<u8>,
}

impl QueuedVoicePacket {
    pub fn payload_len(&self) -> usize {
        self.payload.len()
    }

    pub fn age_seconds(&self, now_seconds: f32) -> f32 {
        now_seconds - self.received_time_seconds
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VoicePacketRecordResult {
    pub freshness: VoicePacketFreshness,
    pub queued: bool,
    pub speaker_player_id: NetworkPlayerId,
    pub sequence: NetworkMessageSequence,
    pub voice_frame_sequence: u32,
    pub route_metadata: Option<VoiceRouteMetadata>,
    pub payload_len: usize,
}

pub(crate) fn check_and_record_voice_frame_sequence(
    speakers: &mut Vec<SpeakerSequenceState>,
    speaker_player_id: NetworkPlayerId,
    voice_frame_sequence: u32,
) -> VoicePacketFreshness {
    if let Some(existing) = speakers
        .iter_mut()
        .find(|speaker| speaker.speaker_player_id == speaker_player_id)
    {
        if existing
            .recent_voice_frame_sequences
            .contains(&voice_frame_sequence)
        {
            return VoicePacketFreshness::Duplicate;
        }

        if voice_frame_sequence_is_too_far_behind(
            voice_frame_sequence,
            existing.highest_voice_frame_sequence,
        ) {
            return VoicePacketFreshness::Stale;
        }

        if voice_frame_sequence > existing.highest_voice_frame_sequence {
            existing.highest_voice_frame_sequence = voice_frame_sequence;
        }

        existing
            .recent_voice_frame_sequences
            .push(voice_frame_sequence);

        if existing.recent_voice_frame_sequences.len() > DEFAULT_VOICE_RECENT_SEQUENCE_HISTORY {
            let excess =
                existing.recent_voice_frame_sequences.len() - DEFAULT_VOICE_RECENT_SEQUENCE_HISTORY;
            existing.recent_voice_frame_sequences.drain(0..excess);
        }

        return VoicePacketFreshness::Accepted;
    }

    speakers.push(SpeakerSequenceState {
        speaker_player_id,
        highest_voice_frame_sequence: voice_frame_sequence,
        recent_voice_frame_sequences: vec![voice_frame_sequence],
    });

    if speakers.len() > MAX_TRACKED_VOICE_SPEAKERS {
        let excess = speakers.len() - MAX_TRACKED_VOICE_SPEAKERS;
        speakers.drain(0..excess);
    }

    VoicePacketFreshness::Accepted
}

fn voice_frame_sequence_is_too_far_behind(
    voice_frame_sequence: u32,
    highest_voice_frame_sequence: u32,
) -> bool {
    highest_voice_frame_sequence.saturating_sub(voice_frame_sequence)
        > DEFAULT_VOICE_JITTER_MAX_LATE_PACKET_WINDOW
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::voice_io::{
        DEFAULT_VOICE_FRAME_MS,
        DEFAULT_VOICE_SAMPLE_RATE_HZ,
    };
    use crate::network::dto::VoiceContextDto;

    fn id(value: u64) -> NetworkPlayerId {
        NetworkPlayerId::new(value)
    }

    fn seq(value: u32) -> NetworkMessageSequence {
        NetworkMessageSequence::new(value)
    }

    fn voice_message(
        speaker: u64,
        sequence: u32,
        voice_frame_sequence: u32,
        metadata: Option<VoiceRouteMetadata>,
    ) -> VoicePacketMessage {
        VoicePacketMessage {
            sequence: seq(sequence),
            voice_frame_sequence,
            speaker_player_id: id(speaker),
            route_metadata: metadata.map(VoiceRouteMetadata::to_dto),
            payload_format: VoicePayloadFormatDto::PcmI16Le,
            sample_rate_hz: DEFAULT_VOICE_SAMPLE_RATE_HZ,
            frame_ms: DEFAULT_VOICE_FRAME_MS,
            payload: vec![1, 2, 3, 4],
        }
    }

    #[test]
    fn sequence_tracker_accepts_first_and_newer_voice_frames() {
        let mut speakers = Vec::new();

        assert_eq!(
            check_and_record_voice_frame_sequence(&mut speakers, id(1), 1),
            VoicePacketFreshness::Accepted
        );
        assert_eq!(
            check_and_record_voice_frame_sequence(&mut speakers, id(1), 2),
            VoicePacketFreshness::Accepted
        );
    }

    #[test]
    fn sequence_tracker_rejects_duplicate_voice_frames() {
        let mut speakers = Vec::new();

        assert_eq!(
            check_and_record_voice_frame_sequence(&mut speakers, id(1), 10),
            VoicePacketFreshness::Accepted
        );
        assert_eq!(
            check_and_record_voice_frame_sequence(&mut speakers, id(1), 10),
            VoicePacketFreshness::Duplicate
        );
    }

    #[test]
    fn sequence_tracker_accepts_small_out_of_order_voice_frames_for_jitter_buffering() {
        let mut speakers = Vec::new();

        assert_eq!(
            check_and_record_voice_frame_sequence(&mut speakers, id(1), 12),
            VoicePacketFreshness::Accepted
        );
        assert_eq!(
            check_and_record_voice_frame_sequence(&mut speakers, id(1), 11),
            VoicePacketFreshness::Accepted
        );
    }

    #[test]
    fn sequence_tracker_rejects_very_old_voice_frames_as_stale() {
        let mut speakers = Vec::new();

        assert_eq!(
            check_and_record_voice_frame_sequence(&mut speakers, id(1), 200),
            VoicePacketFreshness::Accepted
        );
        assert_eq!(
            check_and_record_voice_frame_sequence(&mut speakers, id(1), 50),
            VoicePacketFreshness::Stale
        );
    }

    #[test]
    fn sequence_tracker_tracks_speakers_independently() {
        let mut speakers = Vec::new();

        assert_eq!(
            check_and_record_voice_frame_sequence(&mut speakers, id(1), 10),
            VoicePacketFreshness::Accepted
        );
        assert_eq!(
            check_and_record_voice_frame_sequence(&mut speakers, id(2), 10),
            VoicePacketFreshness::Accepted
        );
        assert_eq!(
            check_and_record_voice_frame_sequence(&mut speakers, id(1), 10),
            VoicePacketFreshness::Duplicate
        );
        assert_eq!(
            check_and_record_voice_frame_sequence(&mut speakers, id(2), 11),
            VoicePacketFreshness::Accepted
        );
    }

    #[test]
    fn route_metadata_clamps_gain_and_round_trips_through_dto() {
        let high = VoiceRouteMetadata::new(5.0, VoiceGameContext::Lobby);
        let low = VoiceRouteMetadata::new(-5.0, VoiceGameContext::EndGame);

        assert_eq!(high.gain, 1.0);
        assert_eq!(low.gain, 0.0);
        assert_eq!(VoiceRouteMetadata::from_dto(high.to_dto()), high);
        assert_eq!(VoiceRouteMetadata::from_dto(low.to_dto()), low);
    }

    #[test]
    fn packet_with_route_metadata_sets_authoritative_listener_metadata_without_changing_voice_seq() {
        let original = voice_message(1, 7, 123, None);
        let forwarded = packet_with_route_metadata(original, 0.25, VoiceGameContext::MatchPlaying);

        assert_eq!(forwarded.voice_frame_sequence, 123);

        let metadata = forwarded
            .route_metadata
            .expect("forwarded packet should have metadata");
        assert_eq!(metadata.route_gain, 0.25);
        assert_eq!(metadata.context, VoiceContextDto::MatchPlaying);
    }

    #[test]
    fn queued_voice_packet_carries_payload_metadata_and_voice_sequence() {
        let metadata = VoiceRouteMetadata::new(0.5, VoiceGameContext::Lobby);
        let packet = QueuedVoicePacket {
            speaker_player_id: id(2),
            sequence: seq(9),
            voice_frame_sequence: 44,
            route_metadata: metadata,
            received_time_seconds: 10.0,
            payload_format: VoicePayloadFormatDto::PcmI16Le,
            sample_rate_hz: 48_000,
            frame_ms: 20,
            payload: vec![1, 2, 3, 4],
        };

        assert_eq!(packet.sequence, seq(9));
        assert_eq!(packet.voice_frame_sequence, 44);
        assert_eq!(packet.payload_format, VoicePayloadFormatDto::PcmI16Le);
        assert_eq!(packet.sample_rate_hz, 48_000);
        assert_eq!(packet.frame_ms, 20);
        assert_eq!(packet.payload_len(), 4);
        assert_eq!(packet.age_seconds(10.5), 0.5);
    }
}
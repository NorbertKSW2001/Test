use crate::audio::voice_io::{
    DEFAULT_VOICE_FRAME_MS,
    DEFAULT_VOICE_SAMPLE_RATE_HZ,
};
use crate::network::dto::{
    VoicePacketMessage,
    VoicePayloadFormatDto,
};
use crate::network::ids::{
    NetworkMessageSequence,
    NetworkPlayerId,
};

use super::context::VoiceGameContext;
use super::packet::{
    check_and_record_voice_frame_sequence,
    QueuedVoicePacket,
    SpeakerSequenceState,
    VoicePacketFreshness,
    VoicePacketRecordResult,
    VoiceRouteMetadata,
    MAX_TRACKED_VOICE_SPEAKERS,
};

pub const DEFAULT_MAX_QUEUED_VOICE_PACKETS_PER_SPEAKER: usize = 24;
pub const DEFAULT_MAX_VOICE_PACKET_AGE_SECONDS: f32 = 1.25;

pub const DEFAULT_VOICE_JITTER_TARGET_DELAY_SECONDS: f32 = 0.060;
pub const DEFAULT_VOICE_JITTER_MISSING_PACKET_GRACE_SECONDS: f32 = 0.040;
pub const DEFAULT_VOICE_JITTER_MAX_CONCEALMENTS_PER_DRAIN: usize = 6;

#[derive(Debug, Clone, PartialEq)]
pub struct VoiceSpeakerBuffer {
    pub speaker_player_id: NetworkPlayerId,
    pub packets: Vec<QueuedVoicePacket>,
    next_playout_voice_frame_sequence: Option<u32>,
}

impl VoiceSpeakerBuffer {
    fn new(speaker_player_id: NetworkPlayerId) -> Self {
        Self {
            speaker_player_id,
            packets: Vec::new(),
            next_playout_voice_frame_sequence: None,
        }
    }

    fn buffered_count(&self) -> usize {
        self.packets.len()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum VoicePlayoutItem {
    Packet(QueuedVoicePacket),
    ConcealedSilence {
        speaker_player_id: NetworkPlayerId,
        sequence: NetworkMessageSequence,
        voice_frame_sequence: u32,
        context: VoiceGameContext,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoiceJitterBufferDrainSummary {
    pub speaker_player_id: NetworkPlayerId,
    pub buffered_before: usize,
    pub released: usize,
    pub concealed: usize,
    pub buffered_after: usize,
    pub waiting_for_voice_frame_sequence: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct VoiceRuntime {
    speakers: Vec<SpeakerSequenceState>,
    speaker_buffers: Vec<VoiceSpeakerBuffer>,
    max_packets_per_speaker: usize,
    max_packet_age_seconds: f32,
    jitter_target_delay_seconds: f32,
    missing_packet_grace_seconds: f32,
}

impl VoiceRuntime {
    pub fn new() -> Self {
        Self::with_limits(
            DEFAULT_MAX_QUEUED_VOICE_PACKETS_PER_SPEAKER,
            DEFAULT_MAX_VOICE_PACKET_AGE_SECONDS,
        )
    }

    pub fn with_limits(max_packets_per_speaker: usize, max_packet_age_seconds: f32) -> Self {
        Self {
            speakers: Vec::new(),
            speaker_buffers: Vec::new(),
            max_packets_per_speaker: max_packets_per_speaker.max(1),
            max_packet_age_seconds: max_packet_age_seconds.max(0.0),
            jitter_target_delay_seconds: DEFAULT_VOICE_JITTER_TARGET_DELAY_SECONDS,
            missing_packet_grace_seconds: DEFAULT_VOICE_JITTER_MISSING_PACKET_GRACE_SECONDS,
        }
    }

    pub fn with_jitter_settings(
        max_packets_per_speaker: usize,
        max_packet_age_seconds: f32,
        jitter_target_delay_seconds: f32,
    ) -> Self {
        Self::with_full_jitter_settings(
            max_packets_per_speaker,
            max_packet_age_seconds,
            jitter_target_delay_seconds,
            DEFAULT_VOICE_JITTER_MISSING_PACKET_GRACE_SECONDS,
        )
    }

    pub fn with_full_jitter_settings(
        max_packets_per_speaker: usize,
        max_packet_age_seconds: f32,
        jitter_target_delay_seconds: f32,
        missing_packet_grace_seconds: f32,
    ) -> Self {
        Self {
            speakers: Vec::new(),
            speaker_buffers: Vec::new(),
            max_packets_per_speaker: max_packets_per_speaker.max(1),
            max_packet_age_seconds: max_packet_age_seconds.max(0.0),
            jitter_target_delay_seconds: jitter_target_delay_seconds.max(0.0),
            missing_packet_grace_seconds: missing_packet_grace_seconds.max(0.0),
        }
    }

    pub fn reset(&mut self) {
        self.speakers.clear();
        self.speaker_buffers.clear();
    }

    pub fn check_and_record(
        &mut self,
        speaker_player_id: NetworkPlayerId,
        voice_frame_sequence: u32,
    ) -> VoicePacketFreshness {
        check_and_record_voice_frame_sequence(
            &mut self.speakers,
            speaker_player_id,
            voice_frame_sequence,
        )
    }

    pub fn record_incoming_packet(
        &mut self,
        packet: VoicePacketMessage,
        received_time_seconds: f32,
    ) -> VoicePacketRecordResult {
        let payload_len = packet.payload.len();
        let route_metadata = packet.route_metadata.map(VoiceRouteMetadata::from_dto);
        let freshness = self.check_and_record(
            packet.speaker_player_id,
            packet.voice_frame_sequence,
        );

        if freshness != VoicePacketFreshness::Accepted {
            return VoicePacketRecordResult {
                freshness,
                queued: false,
                speaker_player_id: packet.speaker_player_id,
                sequence: packet.sequence,
                voice_frame_sequence: packet.voice_frame_sequence,
                route_metadata,
                payload_len,
            };
        }

        let Some(route_metadata) = route_metadata else {
            return VoicePacketRecordResult {
                freshness,
                queued: false,
                speaker_player_id: packet.speaker_player_id,
                sequence: packet.sequence,
                voice_frame_sequence: packet.voice_frame_sequence,
                route_metadata: None,
                payload_len,
            };
        };

        if self.packet_is_older_than_playout_cursor(
            packet.speaker_player_id,
            packet.voice_frame_sequence,
        ) {
            return VoicePacketRecordResult {
                freshness: VoicePacketFreshness::Stale,
                queued: false,
                speaker_player_id: packet.speaker_player_id,
                sequence: packet.sequence,
                voice_frame_sequence: packet.voice_frame_sequence,
                route_metadata: Some(route_metadata),
                payload_len,
            };
        }

        let queued_packet = QueuedVoicePacket {
            speaker_player_id: packet.speaker_player_id,
            sequence: packet.sequence,
            voice_frame_sequence: packet.voice_frame_sequence,
            route_metadata,
            received_time_seconds,
            payload_format: packet.payload_format,
            sample_rate_hz: packet.sample_rate_hz,
            frame_ms: packet.frame_ms,
            payload: packet.payload,
        };

        let queued = self.push_queued_packet(queued_packet);

        VoicePacketRecordResult {
            freshness,
            queued,
            speaker_player_id: packet.speaker_player_id,
            sequence: packet.sequence,
            voice_frame_sequence: packet.voice_frame_sequence,
            route_metadata: Some(route_metadata),
            payload_len,
        }
    }

    pub fn queued_packets_for_speaker(
        &self,
        speaker_player_id: NetworkPlayerId,
    ) -> &[QueuedVoicePacket] {
        self.speaker_buffers
            .iter()
            .find(|buffer| buffer.speaker_player_id == speaker_player_id)
            .map(|buffer| buffer.packets.as_slice())
            .unwrap_or(&[])
    }

    pub fn take_queued_packets_for_speaker(
        &mut self,
        speaker_player_id: NetworkPlayerId,
    ) -> Vec<QueuedVoicePacket> {
        let Some(buffer) = self
            .speaker_buffers
            .iter_mut()
            .find(|buffer| buffer.speaker_player_id == speaker_player_id)
        else {
            return Vec::new();
        };

        let mut packets = Vec::new();
        std::mem::swap(&mut packets, &mut buffer.packets);

        self.speaker_buffers
            .retain(|buffer| !buffer.packets.is_empty());

        packets
    }

    pub fn take_all_queued_packets(&mut self) -> Vec<QueuedVoicePacket> {
        let mut packets = Vec::new();

        for buffer in &mut self.speaker_buffers {
            packets.extend(std::mem::take(&mut buffer.packets));
        }

        self.speaker_buffers
            .retain(|buffer| !buffer.packets.is_empty());

        packets
    }

    pub fn take_playout_ready_items(
        &mut self,
        now_seconds: f32,
    ) -> (Vec<VoicePlayoutItem>, Vec<VoiceJitterBufferDrainSummary>) {
        self.prune_old_packets(now_seconds);

        let mut playout_items = Vec::new();
        let mut summaries = Vec::new();

        for buffer in &mut self.speaker_buffers {
            let buffered_before = buffer.buffered_count();
            let mut items_for_speaker = Vec::new();
            let mut concealed_for_speaker = 0usize;

            buffer
                .packets
                .sort_by_key(|packet| packet.voice_frame_sequence);

            if buffer.next_playout_voice_frame_sequence.is_none() {
                if let Some(first_ready) = buffer
                    .packets
                    .iter()
                    .filter(|packet| {
                        packet.age_seconds(now_seconds) >= self.jitter_target_delay_seconds
                    })
                    .min_by_key(|packet| packet.voice_frame_sequence)
                {
                    buffer.next_playout_voice_frame_sequence =
                        Some(first_ready.voice_frame_sequence);
                }
            }

            while let Some(expected_voice_frame_sequence) =
                buffer.next_playout_voice_frame_sequence
            {
                if let Some(index) = buffer
                    .packets
                    .iter()
                    .position(|packet| {
                        packet.voice_frame_sequence == expected_voice_frame_sequence
                    })
                {
                    if buffer.packets[index].age_seconds(now_seconds)
                        < self.jitter_target_delay_seconds
                    {
                        break;
                    }

                    let packet = buffer.packets.remove(index);
                    buffer.next_playout_voice_frame_sequence =
                        Some(packet.voice_frame_sequence.wrapping_add(1));
                    items_for_speaker.push(VoicePlayoutItem::Packet(packet));
                    continue;
                }

                let Some(next_available_packet) = buffer
                    .packets
                    .iter()
                    .filter(|packet| {
                        packet.voice_frame_sequence > expected_voice_frame_sequence
                    })
                    .min_by_key(|packet| packet.voice_frame_sequence)
                else {
                    break;
                };

                let required_age =
                    self.jitter_target_delay_seconds + self.missing_packet_grace_seconds;

                if next_available_packet.age_seconds(now_seconds) < required_age {
                    break;
                }

                if concealed_for_speaker >= DEFAULT_VOICE_JITTER_MAX_CONCEALMENTS_PER_DRAIN {
                    break;
                }

                let context = next_available_packet.route_metadata.context;
                let synthetic_network_sequence = next_available_packet.sequence;

                items_for_speaker.push(VoicePlayoutItem::ConcealedSilence {
                    speaker_player_id: buffer.speaker_player_id,
                    sequence: synthetic_network_sequence,
                    voice_frame_sequence: expected_voice_frame_sequence,
                    context,
                });

                concealed_for_speaker += 1;
                buffer.next_playout_voice_frame_sequence =
                    Some(expected_voice_frame_sequence.wrapping_add(1));
            }

            let released = items_for_speaker
                .iter()
                .filter(|item| matches!(item, VoicePlayoutItem::Packet(_)))
                .count();
            let buffered_after = buffer.buffered_count();

            if buffered_before > 0 || released > 0 || concealed_for_speaker > 0 {
                summaries.push(VoiceJitterBufferDrainSummary {
                    speaker_player_id: buffer.speaker_player_id,
                    buffered_before,
                    released,
                    concealed: concealed_for_speaker,
                    buffered_after,
                    waiting_for_voice_frame_sequence: buffer.next_playout_voice_frame_sequence,
                });
            }

            playout_items.extend(items_for_speaker);
        }

        self.speaker_buffers
            .retain(|buffer| !buffer.packets.is_empty());

        (playout_items, summaries)
    }

    pub fn total_queued_packets(&self) -> usize {
        self.speaker_buffers
            .iter()
            .map(|buffer| buffer.packets.len())
            .sum()
    }

    pub fn speaker_buffer_count(&self) -> usize {
        self.speaker_buffers.len()
    }

    pub fn prune_old_packets(&mut self, now_seconds: f32) -> usize {
        let mut removed = 0;

        for buffer in &mut self.speaker_buffers {
            let before = buffer.packets.len();

            buffer.packets.retain(|packet| {
                now_seconds - packet.received_time_seconds <= self.max_packet_age_seconds
            });

            removed += before - buffer.packets.len();
        }

        self.speaker_buffers
            .retain(|buffer| !buffer.packets.is_empty());

        removed
    }

    fn packet_is_older_than_playout_cursor(
        &self,
        speaker_player_id: NetworkPlayerId,
        voice_frame_sequence: u32,
    ) -> bool {
        self.speaker_buffers
            .iter()
            .find(|buffer| buffer.speaker_player_id == speaker_player_id)
            .and_then(|buffer| buffer.next_playout_voice_frame_sequence)
            .is_some_and(|next_playout| voice_frame_sequence < next_playout)
    }

    fn push_queued_packet(&mut self, packet: QueuedVoicePacket) -> bool {
        if let Some(buffer) = self
            .speaker_buffers
            .iter_mut()
            .find(|buffer| buffer.speaker_player_id == packet.speaker_player_id)
        {
            if buffer
                .packets
                .iter()
                .any(|existing| {
                    existing.voice_frame_sequence == packet.voice_frame_sequence
                })
            {
                return false;
            }

            buffer.packets.push(packet);
            trim_buffer(buffer, self.max_packets_per_speaker);
            buffer
                .packets
                .sort_by_key(|packet| packet.voice_frame_sequence);
            return true;
        }

        let mut buffer = VoiceSpeakerBuffer::new(packet.speaker_player_id);
        buffer.packets.push(packet);
        self.speaker_buffers.push(buffer);

        if self.speaker_buffers.len() > MAX_TRACKED_VOICE_SPEAKERS {
            let excess = self.speaker_buffers.len() - MAX_TRACKED_VOICE_SPEAKERS;
            self.speaker_buffers.drain(0..excess);
        }

        true
    }
}

impl Default for VoiceRuntime {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone)]
pub struct VoiceReceiveTracker {
    runtime: VoiceRuntime,
}

impl VoiceReceiveTracker {
    pub fn new() -> Self {
        Self {
            runtime: VoiceRuntime::new(),
        }
    }

    pub fn reset(&mut self) {
        self.runtime.reset();
    }

    pub fn check_and_record(
        &mut self,
        speaker_player_id: NetworkPlayerId,
        voice_frame_sequence: u32,
    ) -> VoicePacketFreshness {
        self.runtime
            .check_and_record(speaker_player_id, voice_frame_sequence)
    }
}

impl Default for VoiceReceiveTracker {
    fn default() -> Self {
        Self::new()
    }
}

fn trim_buffer(buffer: &mut VoiceSpeakerBuffer, max_packets: usize) {
    if buffer.packets.len() > max_packets {
        let excess = buffer.packets.len() - max_packets;
        buffer
            .packets
            .sort_by_key(|packet| packet.voice_frame_sequence);
        buffer.packets.drain(0..excess);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn item_voice_sequences(items: &[VoicePlayoutItem]) -> Vec<u32> {
        items
            .iter()
            .map(|item| match item {
                VoicePlayoutItem::Packet(packet) => packet.voice_frame_sequence,
                VoicePlayoutItem::ConcealedSilence {
                    voice_frame_sequence,
                    ..
                } => *voice_frame_sequence,
            })
            .collect()
    }

    fn item_concealed_flags(items: &[VoicePlayoutItem]) -> Vec<bool> {
        items
            .iter()
            .map(|item| matches!(item, VoicePlayoutItem::ConcealedSilence { .. }))
            .collect()
    }

    #[test]
    fn receive_tracker_accepts_first_and_newer_voice_frames() {
        let mut tracker = VoiceReceiveTracker::new();

        assert_eq!(
            tracker.check_and_record(id(1), 1),
            VoicePacketFreshness::Accepted
        );
        assert_eq!(
            tracker.check_and_record(id(1), 2),
            VoicePacketFreshness::Accepted
        );
    }

    #[test]
    fn receive_tracker_rejects_duplicate_voice_frames() {
        let mut tracker = VoiceReceiveTracker::new();

        assert_eq!(
            tracker.check_and_record(id(1), 10),
            VoicePacketFreshness::Accepted
        );
        assert_eq!(
            tracker.check_and_record(id(1), 10),
            VoicePacketFreshness::Duplicate
        );
    }

    #[test]
    fn receive_tracker_accepts_small_out_of_order_voice_frames_for_jitter_buffering() {
        let mut tracker = VoiceReceiveTracker::new();

        assert_eq!(
            tracker.check_and_record(id(1), 12),
            VoicePacketFreshness::Accepted
        );
        assert_eq!(
            tracker.check_and_record(id(1), 11),
            VoicePacketFreshness::Accepted
        );
    }

    #[test]
    fn receive_tracker_rejects_very_old_voice_frames_as_stale() {
        let mut tracker = VoiceReceiveTracker::new();

        assert_eq!(
            tracker.check_and_record(id(1), 200),
            VoicePacketFreshness::Accepted
        );
        assert_eq!(
            tracker.check_and_record(id(1), 50),
            VoicePacketFreshness::Stale
        );
    }

    #[test]
    fn runtime_queues_accepted_forwarded_packets_with_metadata() {
        let mut runtime = VoiceRuntime::new();
        let metadata = VoiceRouteMetadata::new(0.42, VoiceGameContext::MatchPlaying);

        let result = runtime.record_incoming_packet(
            voice_message(1, 10, 5, Some(metadata)),
            5.0,
        );

        assert_eq!(result.freshness, VoicePacketFreshness::Accepted);
        assert!(result.queued);
        assert_eq!(result.route_metadata, Some(metadata));
        assert_eq!(result.sequence, seq(10));
        assert_eq!(result.voice_frame_sequence, 5);
        assert_eq!(runtime.total_queued_packets(), 1);

        let packets = runtime.queued_packets_for_speaker(id(1));
        assert_eq!(packets.len(), 1);
        assert_eq!(packets[0].route_metadata, metadata);
        assert_eq!(packets[0].sequence, seq(10));
        assert_eq!(packets[0].voice_frame_sequence, 5);
        assert_eq!(packets[0].payload_len(), 4);
        assert_eq!(packets[0].payload_format, VoicePayloadFormatDto::PcmI16Le);
        assert_eq!(packets[0].sample_rate_hz, DEFAULT_VOICE_SAMPLE_RATE_HZ);
        assert_eq!(packets[0].frame_ms, DEFAULT_VOICE_FRAME_MS);
    }

    #[test]
    fn runtime_does_not_queue_packets_without_route_metadata() {
        let mut runtime = VoiceRuntime::new();

        let result = runtime.record_incoming_packet(
            voice_message(1, 10, 5, None),
            5.0,
        );

        assert_eq!(result.freshness, VoicePacketFreshness::Accepted);
        assert!(!result.queued);
        assert_eq!(runtime.total_queued_packets(), 0);
    }

    #[test]
    fn runtime_rejects_duplicate_voice_frames_without_queueing_them() {
        let mut runtime = VoiceRuntime::new();
        let metadata = VoiceRouteMetadata::new(1.0, VoiceGameContext::MeetingDiscussion);

        assert!(runtime
            .record_incoming_packet(voice_message(1, 10, 7, Some(metadata)), 1.0)
            .queued);

        let duplicate = runtime.record_incoming_packet(
            voice_message(1, 99, 7, Some(metadata)),
            1.1,
        );

        assert_eq!(duplicate.freshness, VoicePacketFreshness::Duplicate);
        assert!(!duplicate.queued);
        assert_eq!(runtime.total_queued_packets(), 1);
    }

    #[test]
    fn runtime_tracks_per_speaker_queues_independently() {
        let mut runtime = VoiceRuntime::new();
        let metadata = VoiceRouteMetadata::new(1.0, VoiceGameContext::MeetingDiscussion);

        runtime.record_incoming_packet(voice_message(1, 1, 1, Some(metadata)), 1.0);
        runtime.record_incoming_packet(voice_message(2, 1, 1, Some(metadata)), 1.0);
        runtime.record_incoming_packet(voice_message(1, 2, 2, Some(metadata)), 1.1);

        assert_eq!(runtime.queued_packets_for_speaker(id(1)).len(), 2);
        assert_eq!(runtime.queued_packets_for_speaker(id(2)).len(), 1);
        assert_eq!(runtime.speaker_buffer_count(), 2);
    }

    #[test]
    fn runtime_trims_per_speaker_queue_by_voice_sequence_to_configured_limit() {
        let mut runtime = VoiceRuntime::with_limits(2, 10.0);
        let metadata = VoiceRouteMetadata::new(1.0, VoiceGameContext::MeetingDiscussion);

        runtime.record_incoming_packet(voice_message(1, 100, 1, Some(metadata)), 1.0);
        runtime.record_incoming_packet(voice_message(1, 101, 2, Some(metadata)), 1.1);
        runtime.record_incoming_packet(voice_message(1, 102, 3, Some(metadata)), 1.2);

        let packets = runtime.queued_packets_for_speaker(id(1));
        assert_eq!(packets.len(), 2);
        assert_eq!(packets[0].voice_frame_sequence, 2);
        assert_eq!(packets[1].voice_frame_sequence, 3);
    }

    #[test]
    fn runtime_prunes_old_packets() {
        let mut runtime = VoiceRuntime::with_limits(10, 1.0);
        let metadata = VoiceRouteMetadata::new(1.0, VoiceGameContext::MeetingDiscussion);

        runtime.record_incoming_packet(voice_message(1, 1, 1, Some(metadata)), 1.0);
        runtime.record_incoming_packet(voice_message(1, 2, 2, Some(metadata)), 2.0);
        runtime.record_incoming_packet(voice_message(2, 1, 1, Some(metadata)), 2.5);

        assert_eq!(runtime.prune_old_packets(3.1), 2);
        assert_eq!(runtime.total_queued_packets(), 1);
        assert_eq!(runtime.queued_packets_for_speaker(id(2)).len(), 1);
    }

    #[test]
    fn jitter_buffer_does_not_release_before_target_delay() {
        let mut runtime = VoiceRuntime::with_full_jitter_settings(10, 10.0, 0.060, 0.040);
        let metadata = VoiceRouteMetadata::new(1.0, VoiceGameContext::Lobby);

        runtime.record_incoming_packet(voice_message(2, 100, 1, Some(metadata)), 1.000);

        let (items, _) = runtime.take_playout_ready_items(1.050);

        assert!(items.is_empty());
        assert_eq!(runtime.total_queued_packets(), 1);
    }

    #[test]
    fn jitter_buffer_releases_after_target_delay() {
        let mut runtime = VoiceRuntime::with_full_jitter_settings(10, 10.0, 0.060, 0.040);
        let metadata = VoiceRouteMetadata::new(1.0, VoiceGameContext::Lobby);

        runtime.record_incoming_packet(voice_message(2, 100, 1, Some(metadata)), 1.000);

        let (items, _) = runtime.take_playout_ready_items(1.061);

        assert_eq!(items.len(), 1);
        assert_eq!(item_voice_sequences(&items), vec![1]);
        assert_eq!(item_concealed_flags(&items), vec![false]);
        assert_eq!(runtime.total_queued_packets(), 0);
    }

    #[test]
    fn jitter_buffer_releases_out_of_order_packets_in_voice_sequence_order() {
        let mut runtime = VoiceRuntime::with_full_jitter_settings(10, 10.0, 0.060, 0.040);
        let metadata = VoiceRouteMetadata::new(1.0, VoiceGameContext::Lobby);

        runtime.record_incoming_packet(voice_message(2, 500, 10, Some(metadata)), 1.000);
        runtime.record_incoming_packet(voice_message(2, 100, 12, Some(metadata)), 1.001);
        runtime.record_incoming_packet(voice_message(2, 999, 11, Some(metadata)), 1.002);

        let (items, _) = runtime.take_playout_ready_items(1.120);

        assert_eq!(item_voice_sequences(&items), vec![10, 11, 12]);
        assert_eq!(item_concealed_flags(&items), vec![false, false, false]);
    }

    #[test]
    fn global_network_sequence_gaps_do_not_create_concealed_voice_frames() {
        let mut runtime = VoiceRuntime::with_full_jitter_settings(10, 10.0, 0.060, 0.040);
        let metadata = VoiceRouteMetadata::new(1.0, VoiceGameContext::Lobby);

        runtime.record_incoming_packet(voice_message(2, 10, 1, Some(metadata)), 1.000);
        runtime.record_incoming_packet(voice_message(2, 50, 2, Some(metadata)), 1.001);
        runtime.record_incoming_packet(voice_message(2, 90, 3, Some(metadata)), 1.002);

        let (items, _) = runtime.take_playout_ready_items(1.120);

        assert_eq!(item_voice_sequences(&items), vec![1, 2, 3]);
        assert_eq!(item_concealed_flags(&items), vec![false, false, false]);
        assert_eq!(runtime.total_queued_packets(), 0);
    }

    #[test]
    fn jitter_buffer_waits_briefly_before_concealing_missing_voice_frame() {
        let mut runtime = VoiceRuntime::with_full_jitter_settings(10, 10.0, 0.060, 0.040);
        let metadata = VoiceRouteMetadata::new(1.0, VoiceGameContext::Lobby);

        runtime.record_incoming_packet(voice_message(2, 10, 10, Some(metadata)), 1.000);
        runtime.record_incoming_packet(voice_message(2, 12, 12, Some(metadata)), 1.001);

        let (first_items, _) = runtime.take_playout_ready_items(1.061);
        assert_eq!(item_voice_sequences(&first_items), vec![10]);
        assert_eq!(item_concealed_flags(&first_items), vec![false]);

        let (second_items, _) = runtime.take_playout_ready_items(1.080);
        assert!(second_items.is_empty());
        assert_eq!(runtime.total_queued_packets(), 1);
    }

    #[test]
    fn jitter_buffer_conceals_missing_voice_frame_after_grace_and_releases_later_packet() {
        let mut runtime = VoiceRuntime::with_full_jitter_settings(10, 10.0, 0.060, 0.040);
        let metadata = VoiceRouteMetadata::new(1.0, VoiceGameContext::Lobby);

        runtime.record_incoming_packet(voice_message(2, 10, 10, Some(metadata)), 1.000);
        runtime.record_incoming_packet(voice_message(2, 12, 12, Some(metadata)), 1.001);

        let (items, _) = runtime.take_playout_ready_items(1.120);

        assert_eq!(item_voice_sequences(&items), vec![10, 11, 12]);
        assert_eq!(item_concealed_flags(&items), vec![false, true, false]);
        assert_eq!(runtime.total_queued_packets(), 0);
    }

    #[test]
    fn late_packet_after_concealment_is_not_queued_while_buffer_is_active() {
        let mut runtime = VoiceRuntime::with_full_jitter_settings(10, 10.0, 0.060, 0.040);
        let metadata = VoiceRouteMetadata::new(1.0, VoiceGameContext::Lobby);

        runtime.record_incoming_packet(voice_message(2, 10, 10, Some(metadata)), 1.000);
        runtime.record_incoming_packet(voice_message(2, 12, 12, Some(metadata)), 1.001);
        runtime.record_incoming_packet(voice_message(2, 20, 20, Some(metadata)), 1.002);

        let (items, _) = runtime.take_playout_ready_items(1.120);

        assert_eq!(item_voice_sequences(&items), vec![10, 11, 12, 13, 14, 15, 16, 17]);
        assert_eq!(
            item_concealed_flags(&items),
            vec![false, true, false, true, true, true, true, true]
        );

        assert_eq!(runtime.total_queued_packets(), 1);
        assert_eq!(runtime.queued_packets_for_speaker(id(2))[0].voice_frame_sequence, 20);

        let late = runtime.record_incoming_packet(
            voice_message(2, 11, 11, Some(metadata)),
            1.150,
        );

        assert_eq!(late.freshness, VoicePacketFreshness::Stale);
        assert!(!late.queued);
    }

    #[test]
    fn drained_buffer_does_not_force_future_burst_to_conceal_natural_pause_gap() {
        let mut runtime = VoiceRuntime::with_full_jitter_settings(10, 10.0, 0.060, 0.040);
        let metadata = VoiceRouteMetadata::new(1.0, VoiceGameContext::Lobby);

        runtime.record_incoming_packet(voice_message(2, 10, 10, Some(metadata)), 1.000);

        let (first_items, _) = runtime.take_playout_ready_items(1.120);
        assert_eq!(item_voice_sequences(&first_items), vec![10]);
        assert_eq!(runtime.total_queued_packets(), 0);
        assert_eq!(runtime.speaker_buffer_count(), 0);

        runtime.record_incoming_packet(voice_message(2, 90, 90, Some(metadata)), 2.000);

        let (second_items, _) = runtime.take_playout_ready_items(2.120);
        assert_eq!(item_voice_sequences(&second_items), vec![90]);
        assert_eq!(item_concealed_flags(&second_items), vec![false]);
    }

    #[test]
    fn jitter_buffer_conceals_multiple_missing_voice_frames_before_later_packet() {
        let mut runtime = VoiceRuntime::with_full_jitter_settings(10, 10.0, 0.060, 0.040);
        let metadata = VoiceRouteMetadata::new(1.0, VoiceGameContext::Lobby);

        runtime.record_incoming_packet(voice_message(2, 10, 10, Some(metadata)), 1.000);
        runtime.record_incoming_packet(voice_message(2, 13, 13, Some(metadata)), 1.001);

        let (items, _) = runtime.take_playout_ready_items(1.120);

        assert_eq!(item_voice_sequences(&items), vec![10, 11, 12, 13]);
        assert_eq!(item_concealed_flags(&items), vec![false, true, true, false]);
        assert_eq!(runtime.total_queued_packets(), 0);
    }

    #[test]
    fn jitter_buffer_handles_multiple_speakers_independently() {
        let mut runtime = VoiceRuntime::with_full_jitter_settings(10, 10.0, 0.060, 0.040);
        let metadata = VoiceRouteMetadata::new(1.0, VoiceGameContext::Lobby);

        runtime.record_incoming_packet(voice_message(2, 1, 1, Some(metadata)), 1.000);
        runtime.record_incoming_packet(voice_message(3, 50, 50, Some(metadata)), 1.000);
        runtime.record_incoming_packet(voice_message(3, 51, 51, Some(metadata)), 1.000);

        let (items, _) = runtime.take_playout_ready_items(1.120);

        assert_eq!(items.len(), 3);
        assert_eq!(runtime.total_queued_packets(), 0);
    }
}
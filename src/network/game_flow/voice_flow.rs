use crate::audio::voice_io::{
    VoiceDebugFrameReport,
    DEFAULT_VOICE_FRAME_MS,
    DEFAULT_VOICE_SAMPLE_RATE_HZ,
};
use crate::entities::life_state::LifeState;
use crate::map::grid::GameGrid;
use crate::network::dto::{
    VoicePacketMessage,
    VoicePayloadFormatDto,
};
use crate::network::game_flow::{
    send_host_message_to_network_player,
    GameNetwork,
    UdpHostClientRecord,
};
use crate::network::ids::{
    NetworkMessageSequence,
    NetworkPlayerId,
};
use crate::network::messages::HostToClientMessage;
use crate::network::runtime::NetworkRuntime;
use crate::network::udp_transport::UdpHostTransport;
use crate::network::voice::{
    encode_voice_report_with_encoder,
    packet_with_route_metadata,
    route_voice_packet_with_environment,
    voice_payload_format_from_codec_kind,
    voice_route_gain_breakdown_for_listener,
    VoiceChatMode,
    VoiceCodecEncoder,
    VoiceCodecFrame,
    VoiceGameContext,
    VoicePacketFreshness,
    VoicePacketRecordResult,
    VoiceParticipant,
    VoiceRouteEnvironment,
    VoiceRuntime,
    VoiceRoutingPolicy,
};
use crate::screens::in_match::MatchSession;
use crate::screens::lobby::LobbySession;
use crate::systems::app_state::{
    MatchState,
    MeetingPhase,
};

const MAX_HOST_LIVE_VOICE_FRAMES_PER_TICK: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HostLiveVoiceFrameBuildError {
    UnsupportedSampleRate {
        actual_hz: u32,
        expected_hz: u32,
    },
    InactiveFrame,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct HostLiveVoiceSendSummary {
    speaker_player_id: NetworkPlayerId,
    source_frame_count: usize,
    active_frame_count: usize,
    routed_packet_count: usize,
    dropped_frame_count: usize,
    total_payload_bytes: usize,
    first_sequence: Option<NetworkMessageSequence>,
    last_sequence: Option<NetworkMessageSequence>,
}

impl HostLiveVoiceSendSummary {
    fn new(source_frame_count: usize) -> Self {
        Self {
            speaker_player_id: NetworkPlayerId::HOST,
            source_frame_count,
            active_frame_count: 0,
            routed_packet_count: 0,
            dropped_frame_count: 0,
            total_payload_bytes: 0,
            first_sequence: None,
            last_sequence: None,
        }
    }

    fn record_active_frame(&mut self) {
        self.active_frame_count += 1;
    }

    fn record_routed_packet(&mut self, sequence: NetworkMessageSequence, payload_len: usize) {
        if self.first_sequence.is_none() {
            self.first_sequence = Some(sequence);
        }
        self.last_sequence = Some(sequence);
        self.routed_packet_count += 1;
        self.total_payload_bytes += payload_len;
    }

    fn record_dropped_frame(&mut self) {
        self.dropped_frame_count += 1;
    }

    fn has_work(&self) -> bool {
        self.active_frame_count > 0
            || self.routed_packet_count > 0
            || self.dropped_frame_count > 0
    }
}

#[derive(Debug, Clone)]
struct EncodedHostLiveVoiceSendJob {
    sequence: NetworkMessageSequence,
    voice_frame_sequence: u32,
    encoded: VoiceCodecFrame,
    sample_count: usize,
    rms: f32,
    peak: f32,
}

impl GameNetwork {
    pub fn send_host_live_voice_frames_if_needed(
        &mut self,
        network_runtime: &mut NetworkRuntime,
        lobby_session: Option<&LobbySession>,
        match_session: Option<&MatchSession>,
        lobby_grid: &GameGrid,
        match_grid: &GameGrid,
        frames: &[VoiceDebugFrameReport],
        context_label: &str,
        now_seconds: f32,
    ) {
        if frames.is_empty() {
            return;
        }

        let NetworkRuntime::Host(host_runtime) = network_runtime else {
            return;
        };

        let processed_frames = self
            .host_voice_capture_processor
            .process_frames(frames, context_label, "host");

        let mut summary = HostLiveVoiceSendSummary::new(frames.len());
        let mut send_jobs = Vec::new();

        for report in processed_frames
            .iter()
            .filter(|report| report.activity.active)
            .take(MAX_HOST_LIVE_VOICE_FRAMES_PER_TICK)
        {
            summary.record_active_frame();

            if report.frame.sample_rate_hz != DEFAULT_VOICE_SAMPLE_RATE_HZ {
                summary.record_dropped_frame();
                println!(
                    "[UDP HOST] Dropped host live voice frame context={} unsupported_sample_rate={}Hz expected={}Hz samples={}",
                    context_label,
                    report.frame.sample_rate_hz,
                    DEFAULT_VOICE_SAMPLE_RATE_HZ,
                    report.frame.sample_count()
                );
                continue;
            }

            let encoder = self.host_voice_encoder.get_or_insert_with(|| {
                VoiceCodecEncoder::opus_default()
                    .expect("Opus encoder should initialize after Tranche 7-A tests pass")
            });

            let encoded = match encode_voice_report_with_encoder(encoder, report) {
                Ok(encoded) => encoded,
                Err(error) => {
                    summary.record_dropped_frame();
                    println!(
                        "[UDP HOST] Dropped host live voice frame context={} encode_error={} samples={} sample_rate={}Hz",
                        context_label,
                        error,
                        report.frame.sample_count(),
                        report.frame.sample_rate_hz
                    );
                    continue;
                }
            };

            let sequence = host_runtime.next_sequence();
            let voice_frame_sequence = self.next_host_voice_frame_sequence();

            send_jobs.push(EncodedHostLiveVoiceSendJob {
                sequence,
                voice_frame_sequence,
                encoded,
                sample_count: report.frame.sample_count(),
                rms: report.activity.rms,
                peak: report.activity.peak,
            });
        }

        if send_jobs.is_empty() {
            if summary.has_work() {
                println!(
                    "[UDP HOST] Host live voice send summary context={} speaker={} source_frames={} active_frames={} routed_packets={} dropped_frames={} payload_bytes={} first_seq={:?} last_seq={:?}",
                    context_label,
                    summary.speaker_player_id.value(),
                    summary.source_frame_count,
                    summary.active_frame_count,
                    summary.routed_packet_count,
                    summary.dropped_frame_count,
                    summary.total_payload_bytes,
                    summary.first_sequence,
                    summary.last_sequence
                );
            }
            return;
        }

        let Some(transport) = self.udp_host_transport.as_ref() else {
            return;
        };

        for job in send_jobs {
            let sequence = job.sequence;
            let payload_len = job.encoded.payload.len();
            let payload_format = voice_payload_format_from_codec_kind(job.encoded.kind);
            let sample_rate_hz = job.encoded.sample_rate_hz;
            let frame_ms = job.encoded.frame_ms;
            let voice_frame_sequence = job.voice_frame_sequence;
            let sample_count = job.sample_count;
            let rms = job.rms;
            let peak = job.peak;
            let packet = build_host_live_voice_packet_from_encoded(job);

            println!(
                "[UDP HOST] Built Opus VoicePacket context={} speaker={} net_seq={:?} voice_seq={} payload_format={:?} sample_rate={}Hz frame_ms={} payload_bytes={} samples={} rms={:.4} peak={:.4}",
                context_label,
                NetworkPlayerId::HOST.value(),
                sequence,
                voice_frame_sequence,
                payload_format,
                sample_rate_hz,
                frame_ms,
                payload_len,
                sample_count,
                rms,
                peak
            );

            route_and_forward_voice_packet(
                transport,
                &self.udp_host_clients,
                &mut self.voice_runtime,
                lobby_session,
                match_session,
                lobby_grid,
                match_grid,
                packet,
                now_seconds,
            );

            summary.record_routed_packet(sequence, payload_len);
        }

        if summary.has_work() {
            println!(
                "[UDP HOST] Host live voice send summary context={} speaker={} source_frames={} active_frames={} routed_packets={} dropped_frames={} payload_bytes={} first_seq={:?} last_seq={:?}",
                context_label,
                summary.speaker_player_id.value(),
                summary.source_frame_count,
                summary.active_frame_count,
                summary.routed_packet_count,
                summary.dropped_frame_count,
                summary.total_payload_bytes,
                summary.first_sequence,
                summary.last_sequence
            );
        }
    }
}

pub(super) fn route_and_forward_voice_packet(
    transport: &UdpHostTransport,
    udp_host_clients: &[UdpHostClientRecord],
    host_voice_runtime: &mut VoiceRuntime,
    lobby_session: Option<&LobbySession>,
    match_session: Option<&MatchSession>,
    lobby_grid: &GameGrid,
    match_grid: &GameGrid,
    voice_packet: VoicePacketMessage,
    now_seconds: f32,
) {
    println!(
        "[VOICE ROUTE] Begin speaker={} net_seq={:?} voice_seq={} payload_format={:?} sample_rate={}Hz frame_ms={} payload_bytes={} lobby_active={} match_active={}",
        voice_packet.speaker_player_id.value(),
        voice_packet.sequence,
        voice_packet.voice_frame_sequence,
        voice_packet.payload_format,
        voice_packet.sample_rate_hz,
        voice_packet.frame_ms,
        voice_packet.payload.len(),
        lobby_session.is_some(),
        match_session.is_some()
    );

    let Some((context, participants)) = current_voice_context_and_participants(
        lobby_session,
        match_session,
        udp_host_clients,
    ) else {
        println!(
            "[UDP HOST] Dropping VoicePacket from player {} because no voice context is active",
            voice_packet.speaker_player_id.value()
        );
        return;
    };

    let policy = VoiceRoutingPolicy::for_context(context);
    let environment = voice_route_environment_for_context(context, lobby_grid, match_grid);

    println!(
        "[VOICE ROUTE] context={:?} mode={} speaker={} participants={}",
        context,
        voice_chat_mode_label(policy.mode),
        voice_packet.speaker_player_id.value(),
        participants.len()
    );

    let mut speaker_found = false;
    for participant in &participants {
        if participant.player_id == voice_packet.speaker_player_id {
            speaker_found = true;
        }

        println!(
            "[VOICE ROUTE] participant id={} connected={} alive={} x={:.2} y={:.2}",
            participant.player_id.value(),
            participant.is_connected,
            participant.is_alive,
            participant.x,
            participant.y
        );
    }

    if !speaker_found {
        println!(
            "[VOICE ROUTE] speaker={} was not found in participants; routing will produce no recipients",
            voice_packet.speaker_player_id.value()
        );
    }

    let route_decisions = route_voice_packet_with_environment(
        voice_packet.speaker_player_id,
        &participants,
        policy,
        environment,
    );

    println!(
        "[VOICE ROUTE] decisions={} speaker={}",
        route_decisions.len(),
        voice_packet.speaker_player_id.value()
    );

    if route_decisions.is_empty() {
        println!(
            "[UDP HOST] VoicePacket from player {} context={:?} routed to nobody",
            voice_packet.speaker_player_id.value(),
            context
        );
        return;
    }

    for decision in route_decisions {
        log_voice_route_decision(
            voice_packet.speaker_player_id,
            decision.recipient_player_id,
            decision.gain,
            &participants,
            policy,
            environment,
        );

        if decision.recipient_player_id == NetworkPlayerId::HOST {
            let record_result = record_host_local_voice_packet(
                host_voice_runtime,
                voice_packet.clone(),
                decision.gain,
                context,
                now_seconds,
            );

            println!(
                "[UDP HOST] Queued host-local VoicePacket speaker={} recipient={} context={:?} gain={:.3} net_seq={:?} voice_seq={} freshness={:?} queued={} bytes={}",
                record_result.speaker_player_id.value(),
                NetworkPlayerId::HOST.value(),
                context,
                decision.gain,
                record_result.sequence,
                record_result.voice_frame_sequence,
                record_result.freshness,
                record_result.queued,
                record_result.payload_len
            );
            continue;
        }

        let forwarded_packet = packet_with_route_metadata(
            voice_packet.clone(),
            decision.gain,
            context,
        );
        let message = HostToClientMessage::VoicePacket(forwarded_packet);

        let sent = send_host_message_to_network_player(
            transport,
            udp_host_clients,
            decision.recipient_player_id,
            &message,
        );

        if sent {
            println!(
                "[UDP HOST] Forwarded VoicePacket speaker={} recipient={} context={:?} gain={:.3} net_seq={:?} voice_seq={}",
                voice_packet.speaker_player_id.value(),
                decision.recipient_player_id.value(),
                context,
                decision.gain,
                voice_packet.sequence,
                voice_packet.voice_frame_sequence
            );
        } else {
            println!(
                "[UDP HOST] Failed to forward VoicePacket speaker={} recipient={} context={:?} gain={:.3} net_seq={:?} voice_seq={}",
                voice_packet.speaker_player_id.value(),
                decision.recipient_player_id.value(),
                context,
                decision.gain,
                voice_packet.sequence,
                voice_packet.voice_frame_sequence
            );
        }
    }
}

fn build_host_live_voice_packet(
    sequence: NetworkMessageSequence,
    voice_frame_sequence: u32,
    report: &VoiceDebugFrameReport,
) -> Result<VoicePacketMessage, HostLiveVoiceFrameBuildError> {
    if !report.activity.active {
        return Err(HostLiveVoiceFrameBuildError::InactiveFrame);
    }

    if report.frame.sample_rate_hz != DEFAULT_VOICE_SAMPLE_RATE_HZ {
        return Err(HostLiveVoiceFrameBuildError::UnsupportedSampleRate {
            actual_hz: report.frame.sample_rate_hz,
            expected_hz: DEFAULT_VOICE_SAMPLE_RATE_HZ,
        });
    }

    Ok(VoicePacketMessage {
        sequence,
        voice_frame_sequence,
        speaker_player_id: NetworkPlayerId::HOST,
        route_metadata: None,
        payload_format: VoicePayloadFormatDto::PcmI16Le,
        sample_rate_hz: report.frame.sample_rate_hz,
        frame_ms: DEFAULT_VOICE_FRAME_MS,
        payload: report.payload.clone(),
    })
}

fn build_host_live_voice_packet_from_encoded(
    job: EncodedHostLiveVoiceSendJob,
) -> VoicePacketMessage {
    VoicePacketMessage {
        sequence: job.sequence,
        voice_frame_sequence: job.voice_frame_sequence,
        speaker_player_id: NetworkPlayerId::HOST,
        route_metadata: None,
        payload_format: voice_payload_format_from_codec_kind(job.encoded.kind),
        sample_rate_hz: job.encoded.sample_rate_hz,
        frame_ms: job.encoded.frame_ms,
        payload: job.encoded.payload,
    }
}

fn record_host_local_voice_packet(
    host_voice_runtime: &mut VoiceRuntime,
    voice_packet: VoicePacketMessage,
    gain: f32,
    context: VoiceGameContext,
    now_seconds: f32,
) -> VoicePacketRecordResult {
    let host_local_packet = packet_with_route_metadata(
        voice_packet,
        gain,
        context,
    );

    host_voice_runtime.record_incoming_packet(
        host_local_packet,
        now_seconds,
    )
}

fn current_voice_context_and_participants(
    lobby_session: Option<&LobbySession>,
    match_session: Option<&MatchSession>,
    udp_host_clients: &[UdpHostClientRecord],
) -> Option<(VoiceGameContext, Vec<VoiceParticipant>)> {
    if let Some(session) = match_session {
        return Some((
            voice_context_for_match_state(&session.match_state),
            match_voice_participants(session, udp_host_clients),
        ));
    }

    let session = lobby_session?;

    Some((
        VoiceGameContext::Lobby,
        lobby_voice_participants(session, udp_host_clients),
    ))
}

fn voice_context_for_match_state(match_state: &MatchState) -> VoiceGameContext {
    match match_state {
        MatchState::Playing => VoiceGameContext::MatchPlaying,
        MatchState::BodyReported(_) => VoiceGameContext::BodyReported,
        MatchState::Meeting(state) => match state.phase {
            MeetingPhase::Discussion => VoiceGameContext::MeetingDiscussion,
            MeetingPhase::Results => VoiceGameContext::MeetingResults,
        },
        MatchState::Verdict(_) => VoiceGameContext::Verdict,
        MatchState::EndGame(_) => VoiceGameContext::EndGame,
    }
}

fn lobby_voice_participants(
    session: &LobbySession,
    udp_host_clients: &[UdpHostClientRecord],
) -> Vec<VoiceParticipant> {
    println!(
        "[VOICE ROUTE] Building lobby participants: lobby_players={} udp_clients={}",
        session.players.len(),
        udp_host_clients.len()
    );

    session
        .players
        .iter()
        .filter_map(|lobby_player| {
            let player = session.entity_manager.get_player(lobby_player.entity_id)?;
            let (x, y) = player.audio_position();

            let participant = VoiceParticipant::new(
                lobby_player.network_player_id,
                x,
                y,
                true,
                voice_player_is_connected(lobby_player.network_player_id, udp_host_clients),
            );

            println!(
                "[VOICE ROUTE] lobby participant candidate id={} entity={} connected={} x={:.2} y={:.2}",
                participant.player_id.value(),
                lobby_player.entity_id,
                participant.is_connected,
                participant.x,
                participant.y
            );

            Some(participant)
        })
        .collect()
}

fn match_voice_participants(
    session: &MatchSession,
    udp_host_clients: &[UdpHostClientRecord],
) -> Vec<VoiceParticipant> {
    println!(
        "[VOICE ROUTE] Building match participants: udp_clients={}",
        udp_host_clients.len()
    );

    session
        .entity_manager
        .players()
        .filter_map(|player| {
            let local_entity_id = player.actor.entity_id;
            let network_player_id = session
                .network_entity_map
                .network_player_for_local_entity(local_entity_id)?;

            let (x, y) = player.audio_position();

            let participant = VoiceParticipant::new(
                network_player_id,
                x,
                y,
                matches!(player.life_state, LifeState::Alive),
                voice_player_is_connected(network_player_id, udp_host_clients),
            );

            println!(
                "[VOICE ROUTE] match participant candidate id={} entity={} connected={} alive={} x={:.2} y={:.2}",
                participant.player_id.value(),
                local_entity_id,
                participant.is_connected,
                participant.is_alive,
                participant.x,
                participant.y
            );

            Some(participant)
        })
        .collect()
}

fn voice_player_is_connected(
    network_player_id: NetworkPlayerId,
    udp_host_clients: &[UdpHostClientRecord],
) -> bool {
    network_player_id == NetworkPlayerId::HOST
        || udp_host_clients
            .iter()
            .any(|client| client.player_id == network_player_id)
}

fn voice_route_environment_for_context<'a>(
    context: VoiceGameContext,
    lobby_grid: &'a GameGrid,
    match_grid: &'a GameGrid,
) -> VoiceRouteEnvironment<'a> {
    match context {
        VoiceGameContext::Lobby => VoiceRouteEnvironment::grid(lobby_grid),
        VoiceGameContext::MatchPlaying => VoiceRouteEnvironment::grid(match_grid),
        VoiceGameContext::BodyReported
        | VoiceGameContext::MeetingDiscussion
        | VoiceGameContext::MeetingResults
        | VoiceGameContext::Verdict
        | VoiceGameContext::EndGame => VoiceRouteEnvironment::none(),
    }
}

fn log_voice_route_decision(
    speaker_player_id: NetworkPlayerId,
    recipient_player_id: NetworkPlayerId,
    final_gain: f32,
    participants: &[VoiceParticipant],
    policy: VoiceRoutingPolicy,
    environment: VoiceRouteEnvironment<'_>,
) {
    let Some(speaker) = participants
        .iter()
        .copied()
        .find(|participant| participant.player_id == speaker_player_id)
    else {
        println!(
            "[VOICE ROUTE] decision speaker={} recipient={} gain={:.3}",
            speaker_player_id.value(),
            recipient_player_id.value(),
            final_gain
        );
        return;
    };

    let Some(listener) = participants
        .iter()
        .copied()
        .find(|participant| participant.player_id == recipient_player_id)
    else {
        println!(
            "[VOICE ROUTE] decision speaker={} recipient={} gain={:.3}",
            speaker_player_id.value(),
            recipient_player_id.value(),
            final_gain
        );
        return;
    };

    let Some(breakdown) =
        voice_route_gain_breakdown_for_listener(speaker, listener, policy, environment)
    else {
        println!(
            "[VOICE ROUTE] decision speaker={} recipient={} gain={:.3}",
            speaker_player_id.value(),
            recipient_player_id.value(),
            final_gain
        );
        return;
    };

    let distance_label = breakdown
        .distance_tiles
        .map(|distance| format!("{:.2}", distance))
        .unwrap_or_else(|| "n/a".to_string());

    println!(
        "[VOICE ROUTE] decision speaker={} recipient={} distance={} distance_gain={:.3} environment_gain={:.3} final_gain={:.3}",
        speaker_player_id.value(),
        recipient_player_id.value(),
        distance_label,
        breakdown.distance_gain,
        breakdown.environment_gain,
        breakdown.final_gain
    );
}

fn voice_chat_mode_label(mode: VoiceChatMode) -> &'static str {
    match mode {
        VoiceChatMode::Disabled => "Disabled",
        VoiceChatMode::Proximity { .. } => "Proximity",
        VoiceChatMode::Global => "Global",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::voice_io::{
        decode_pcm_i16_le,
        encode_pcm_i16_le,
        VoiceActivityStats,
        VoiceAudioFrame,
    };

    fn id(value: u64) -> NetworkPlayerId {
        NetworkPlayerId::new(value)
    }

    fn seq(value: u32) -> NetworkMessageSequence {
        NetworkMessageSequence::new(value)
    }

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 0.0001,
            "actual={} expected={}",
            actual,
            expected
        );
    }

    fn voice_packet(speaker: u64, sequence: u32, payload: Vec<u8>) -> VoicePacketMessage {
        VoicePacketMessage {
            sequence: seq(sequence),
            voice_frame_sequence: sequence,
            speaker_player_id: id(speaker),
            route_metadata: None,
            payload_format: VoicePayloadFormatDto::PcmI16Le,
            sample_rate_hz: DEFAULT_VOICE_SAMPLE_RATE_HZ,
            frame_ms: DEFAULT_VOICE_FRAME_MS,
            payload,
        }
    }

    fn active_report(sample_rate_hz: u32, samples: Vec<f32>) -> VoiceDebugFrameReport {
        let frame = VoiceAudioFrame::new(samples, sample_rate_hz);
        let payload = frame.encode_payload_i16();

        VoiceDebugFrameReport {
            activity: frame.activity(),
            payload_len: payload.len(),
            payload,
            frame,
        }
    }

    fn inactive_report(sample_rate_hz: u32, sample_count: usize) -> VoiceDebugFrameReport {
        let frame = VoiceAudioFrame::silence(sample_count, sample_rate_hz);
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

    fn open_grid(width: usize, height: usize) -> GameGrid {
        GameGrid {
            width,
            height,
            walkable: vec![true; width * height],
            opaque: vec![false; width * height],
        }
    }

    #[test]
    fn host_live_voice_packet_uses_host_speaker_and_preserves_payload_metadata() {
        let report = active_report(DEFAULT_VOICE_SAMPLE_RATE_HZ, vec![0.25; 960]);
        let packet = build_host_live_voice_packet(seq(77), 5, &report)
            .expect("active 48kHz frame should build packet");

        assert_eq!(packet.sequence, seq(77));
        assert_eq!(packet.voice_frame_sequence, 5);
        assert_eq!(packet.speaker_player_id, NetworkPlayerId::HOST);
        assert_eq!(packet.route_metadata, None);
        assert_eq!(packet.payload_format, VoicePayloadFormatDto::PcmI16Le);
        assert_eq!(packet.sample_rate_hz, DEFAULT_VOICE_SAMPLE_RATE_HZ);
        assert_eq!(packet.frame_ms, DEFAULT_VOICE_FRAME_MS);
        assert_eq!(packet.payload.len(), 1_920);
        assert_eq!(packet.payload, report.payload);
    }

    #[test]
    fn host_live_voice_packet_rejects_inactive_frame() {
        let report = inactive_report(DEFAULT_VOICE_SAMPLE_RATE_HZ, 960);
        let error = build_host_live_voice_packet(seq(1), 1, &report)
            .expect_err("inactive frame should not be transmitted");

        assert_eq!(error, HostLiveVoiceFrameBuildError::InactiveFrame);
    }

    #[test]
    fn host_live_voice_packet_rejects_non_default_sample_rate() {
        let report = active_report(44_100, vec![0.25; 882]);
        let error = build_host_live_voice_packet(seq(1), 1, &report)
            .expect_err("non-48kHz frame should be dropped for now");

        assert_eq!(
            error,
            HostLiveVoiceFrameBuildError::UnsupportedSampleRate {
                actual_hz: 44_100,
                expected_hz: DEFAULT_VOICE_SAMPLE_RATE_HZ,
            }
        );
    }

    #[test]
    fn host_local_voice_packet_is_recorded_with_route_metadata() {
        let mut runtime = VoiceRuntime::new();
        let packet = voice_packet(2, 10, vec![1, 2, 3, 4]);

        let result = record_host_local_voice_packet(
            &mut runtime,
            packet,
            0.5,
            VoiceGameContext::Lobby,
            42.0,
        );

        assert_eq!(result.freshness, VoicePacketFreshness::Accepted);
        assert!(result.queued);
        assert_eq!(result.speaker_player_id, id(2));
        assert_eq!(result.sequence, seq(10));
        assert_eq!(result.payload_len, 4);

        let metadata = result
            .route_metadata
            .expect("host-local packet should have route metadata");

        assert_eq!(metadata.gain, 0.5);
        assert_eq!(metadata.context, VoiceGameContext::Lobby);
        assert_eq!(runtime.total_queued_packets(), 1);

        let packets = runtime.queued_packets_for_speaker(id(2));
        assert_eq!(packets.len(), 1);
        assert_eq!(packets[0].speaker_player_id, id(2));
        assert_eq!(packets[0].sequence, seq(10));
        assert_eq!(packets[0].route_metadata.gain, 0.5);
        assert_eq!(packets[0].route_metadata.context, VoiceGameContext::Lobby);
        assert_eq!(packets[0].payload_format, VoicePayloadFormatDto::PcmI16Le);
        assert_eq!(packets[0].sample_rate_hz, DEFAULT_VOICE_SAMPLE_RATE_HZ);
        assert_eq!(packets[0].frame_ms, DEFAULT_VOICE_FRAME_MS);
    }

    #[test]
    fn duplicate_host_local_voice_packet_is_not_queued_twice() {
        let mut runtime = VoiceRuntime::new();
        let packet = voice_packet(2, 10, vec![1, 2, 3, 4]);

        let first = record_host_local_voice_packet(
            &mut runtime,
            packet.clone(),
            1.0,
            VoiceGameContext::MeetingDiscussion,
            10.0,
        );
        let second = record_host_local_voice_packet(
            &mut runtime,
            packet,
            1.0,
            VoiceGameContext::MeetingDiscussion,
            10.1,
        );

        assert_eq!(first.freshness, VoicePacketFreshness::Accepted);
        assert!(first.queued);
        assert_eq!(second.freshness, VoicePacketFreshness::Duplicate);
        assert!(!second.queued);
        assert_eq!(runtime.total_queued_packets(), 1);
    }

    #[test]
    fn host_local_voice_packet_gain_is_clamped_by_metadata_constructor() {
        let mut runtime = VoiceRuntime::new();
        let packet = voice_packet(2, 11, vec![1, 2, 3, 4]);

        let result = record_host_local_voice_packet(
            &mut runtime,
            packet,
            9.0,
            VoiceGameContext::MatchPlaying,
            5.0,
        );

        let metadata = result
            .route_metadata
            .expect("host-local packet should have route metadata");

        assert_eq!(metadata.gain, 1.0);
        assert_eq!(metadata.context, VoiceGameContext::MatchPlaying);
    }

    #[test]
    fn host_live_voice_payload_is_valid_pcm_i16_le() {
        let samples = vec![0.25, -0.25, 0.5, -0.5];
        let report = active_report(DEFAULT_VOICE_SAMPLE_RATE_HZ, samples.clone());
        let packet = build_host_live_voice_packet(seq(5), 5, &report)
            .expect("active frame should build packet");

        assert_eq!(packet.payload_format, VoicePayloadFormatDto::PcmI16Le);
        assert_eq!(packet.voice_frame_sequence, 5);
        assert_eq!(packet.payload, encode_pcm_i16_le(&samples));

        let decoded = decode_pcm_i16_le(&packet.payload)
            .expect("i16 payload should decode");

        assert_eq!(decoded.len(), samples.len());

        for (actual, expected) in decoded.iter().zip(samples.iter()) {
            assert_close(*actual, *expected);
        }
    }

    #[test]
    fn host_live_voice_packet_from_encoded_uses_opus_payload_metadata() {
        let frame = VoiceAudioFrame::new(vec![0.05; 960], DEFAULT_VOICE_SAMPLE_RATE_HZ);
        let mut encoder = VoiceCodecEncoder::opus_default()
            .expect("Opus encoder should initialize");
        let encoded = encoder
            .encode_frame(&frame)
            .expect("Opus encode should succeed");
        let payload_len = encoded.payload.len();

        let job = EncodedHostLiveVoiceSendJob {
            sequence: seq(77),
            voice_frame_sequence: 12,
            encoded,
            sample_count: 960,
            rms: 0.05,
            peak: 0.05,
        };

        let packet = build_host_live_voice_packet_from_encoded(job);

        assert_eq!(packet.sequence, seq(77));
        assert_eq!(packet.voice_frame_sequence, 12);
        assert_eq!(packet.speaker_player_id, NetworkPlayerId::HOST);
        assert_eq!(packet.route_metadata, None);
        assert_eq!(packet.payload_format, VoicePayloadFormatDto::Opus);
        assert_eq!(packet.sample_rate_hz, DEFAULT_VOICE_SAMPLE_RATE_HZ);
        assert_eq!(packet.frame_ms, DEFAULT_VOICE_FRAME_MS);
        assert_eq!(packet.payload.len(), payload_len);
        assert!(packet.payload.len() < 1_920);
    }

    #[test]
    fn lobby_context_uses_lobby_grid_environment() {
        let lobby_grid = open_grid(10, 10);
        let match_grid = open_grid(20, 20);

        let environment = voice_route_environment_for_context(
            VoiceGameContext::Lobby,
            &lobby_grid,
            &match_grid,
        );

        assert!(environment.grid.is_some());
        assert_eq!(environment.grid.unwrap().width, 10);
    }

    #[test]
    fn match_playing_context_uses_match_grid_environment() {
        let lobby_grid = open_grid(10, 10);
        let match_grid = open_grid(20, 20);

        let environment = voice_route_environment_for_context(
            VoiceGameContext::MatchPlaying,
            &lobby_grid,
            &match_grid,
        );

        assert!(environment.grid.is_some());
        assert_eq!(environment.grid.unwrap().width, 20);
    }

    #[test]
    fn global_and_disabled_contexts_do_not_attach_environment_grid() {
        let lobby_grid = open_grid(10, 10);
        let match_grid = open_grid(20, 20);

        for context in [
            VoiceGameContext::BodyReported,
            VoiceGameContext::MeetingDiscussion,
            VoiceGameContext::MeetingResults,
            VoiceGameContext::Verdict,
            VoiceGameContext::EndGame,
        ] {
            let environment = voice_route_environment_for_context(
                context,
                &lobby_grid,
                &match_grid,
            );

            assert!(environment.grid.is_none(), "context={:?}", context);
        }
    }
}
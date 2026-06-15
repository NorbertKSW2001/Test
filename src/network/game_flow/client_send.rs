use macroquad::prelude::*;

use crate::audio::voice_io::{
    VoiceDebugFrameReport,
    DEFAULT_VOICE_SAMPLE_RATE_HZ,
};
use crate::network::voice::{
    encode_voice_report_with_encoder,
    voice_payload_format_from_codec_kind,
    VoiceCodecFrame,
    VoiceCodecEncoder,
};
use crate::network::dto::{
    ActivityCompletionMessage,
    InputStateMessage,
    InteractionAttemptMessage,
    InteractionChannelDto,
    MeetingTextChatMessage,
    ReadyToggleMessage,
    VoicePacketMessage,
    VoicePayloadFormatDto,
    VoteSelectionMessage,
};
use crate::network::game_flow::{
    activity_kind_to_dto,
    sanitize_network_chat_text,
    GameNetwork,
};
use crate::network::ids::{
    NetworkMessageSequence,
    NetworkPlayerId,
};
use crate::network::messages::ClientToHostMessage;
use crate::network::runtime::{
    ClientConnectionState,
    NetworkRuntime,
};
use crate::network::udp_transport::UdpClientTransport;
use crate::screens::in_match::{
    current_local_meeting_vote_target_dto,
    take_completed_local_activity_completion,
    take_pending_local_meeting_chat,
    MatchSession,
};
use crate::screens::lobby::{
    ready_state_for_network_player,
    LobbySession,
};
use crate::systems::app_state::{
    MatchState,
    MeetingPhase,
};

const LIVE_NETWORK_VOICE_FRAME_MS: u32 = 20;
const MAX_LIVE_VOICE_FRAMES_PER_TICK: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LiveVoiceSendSummary {
    speaker_player_id: NetworkPlayerId,
    source_frame_count: usize,
    active_frame_count: usize,
    sent_packet_count: usize,
    dropped_frame_count: usize,
    total_payload_bytes: usize,
    first_sequence: Option<NetworkMessageSequence>,
    last_sequence: Option<NetworkMessageSequence>,
}

impl LiveVoiceSendSummary {
    fn new(speaker_player_id: NetworkPlayerId, source_frame_count: usize) -> Self {
        Self {
            speaker_player_id,
            source_frame_count,
            active_frame_count: 0,
            sent_packet_count: 0,
            dropped_frame_count: 0,
            total_payload_bytes: 0,
            first_sequence: None,
            last_sequence: None,
        }
    }

    fn record_sent_packet(&mut self, sequence: NetworkMessageSequence, payload_len: usize) {
        if self.first_sequence.is_none() {
            self.first_sequence = Some(sequence);
        }

        self.last_sequence = Some(sequence);
        self.sent_packet_count += 1;
        self.total_payload_bytes += payload_len;
    }

    fn record_active_frame(&mut self) {
        self.active_frame_count += 1;
    }

    fn record_dropped_frame(&mut self) {
        self.dropped_frame_count += 1;
    }

    fn has_work(&self) -> bool {
        self.active_frame_count > 0 || self.dropped_frame_count > 0 || self.sent_packet_count > 0
    }
}

#[derive(Debug, Clone)]
struct EncodedLiveVoiceSendJob {
    voice_frame_sequence: u32,
    encoded: VoiceCodecFrame,
    sample_count: usize,
    rms: f32,
    peak: f32,
}

impl GameNetwork {
    pub fn send_client_lobby_messages_if_needed(
        &mut self,
        dt: f32,
        network_runtime: &mut NetworkRuntime,
        lobby_session: Option<&LobbySession>,
    ) {
        let Some(transport) = self.udp_client_transport.as_ref() else {
            return;
        };

        let NetworkRuntime::Client(client_runtime) = network_runtime else {
            return;
        };

        if client_runtime.connection_state != ClientConnectionState::Connected {
            return;
        }

        let input_sequence = client_runtime.next_sequence();
        let input_message = ClientToHostMessage::InputState(InputStateMessage {
            sequence: input_sequence,
            dt_hint: dt,
            up: is_key_down(KeyCode::W),
            down: is_key_down(KeyCode::S),
            left: is_key_down(KeyCode::A),
            right: is_key_down(KeyCode::D),
        });

        if let Err(error) = transport.send_to_host(&input_message) {
            println!("[UDP CLIENT] Failed to send lobby InputState: {:?}", error);
        }

        if is_key_pressed(KeyCode::R) {
            let Some(local_network_player_id) = client_runtime.local_player_id else {
                return;
            };

            let current_ready = lobby_session
                .and_then(|session| {
                    ready_state_for_network_player(session, local_network_player_id)
                })
                .unwrap_or(false);
            let next_ready = !current_ready;

            let ready_sequence = client_runtime.next_sequence();
            let ready_message = ClientToHostMessage::ReadyToggle(ReadyToggleMessage {
                sequence: ready_sequence,
                is_ready: next_ready,
            });

            match transport.send_to_host(&ready_message) {
                Ok(()) => {
                    println!("[UDP CLIENT] Sent ReadyToggle ready={}", next_ready);
                }
                Err(error) => {
                    println!("[UDP CLIENT] Failed to send ReadyToggle: {:?}", error);
                }
            }
        }
    }

    pub fn send_client_match_messages_if_needed(
        &mut self,
        dt: f32,
        network_runtime: &mut NetworkRuntime,
        match_session: Option<&mut MatchSession>,
    ) {
        let Some(transport) = self.udp_client_transport.as_ref() else {
            return;
        };

        let NetworkRuntime::Client(client_runtime) = network_runtime else {
            return;
        };

        if client_runtime.connection_state != ClientConnectionState::Connected {
            return;
        }

        let input_sequence = client_runtime.next_sequence();
        let input_message = ClientToHostMessage::InputState(InputStateMessage {
            sequence: input_sequence,
            dt_hint: dt,
            up: is_key_down(KeyCode::W),
            down: is_key_down(KeyCode::S),
            left: is_key_down(KeyCode::A),
            right: is_key_down(KeyCode::D),
        });

        if let Err(error) = transport.send_to_host(&input_message) {
            println!("[UDP CLIENT] Failed to send match InputState: {:?}", error);
        }

        let Some(session) = match_session else {
            return;
        };

        if let Some(completed_activity) = take_completed_local_activity_completion(session) {
            let sequence = client_runtime.next_sequence();
            let completion_message = ClientToHostMessage::ActivityCompletion(
                ActivityCompletionMessage {
                    sequence,
                    kind: activity_kind_to_dto(completed_activity.kind),
                    object_id: completed_activity.object_id,
                    activity_type: completed_activity.activity_type,
                },
            );

            match transport.send_to_host(&completion_message) {
                Ok(()) => {
                    println!("[UDP CLIENT] Sent ActivityCompletion");
                }
                Err(error) => {
                    println!(
                        "[UDP CLIENT] Failed to send ActivityCompletion: {:?}",
                        error
                    );
                }
            }
        }

        while let Some(text) = take_pending_local_meeting_chat(session) {
            let sanitized = sanitize_network_chat_text(&text);
            if sanitized.is_empty() {
                continue;
            }

            let sequence = client_runtime.next_sequence();
            let chat_message = ClientToHostMessage::MeetingTextChat(MeetingTextChatMessage {
                sequence,
                text: sanitized,
            });

            match transport.send_to_host(&chat_message) {
                Ok(()) => {
                    println!("[UDP CLIENT] Sent MeetingTextChat {:?}", sequence);
                }
                Err(error) => {
                    println!("[UDP CLIENT] Failed to send MeetingTextChat: {:?}", error);
                }
            }
        }

        if is_key_pressed(KeyCode::Q) {
            send_client_interaction_attempt(
                transport,
                client_runtime,
                InteractionChannelDto::Report,
                "Report",
            );
        }

        if is_key_pressed(KeyCode::LeftControl) || is_key_pressed(KeyCode::RightControl) {
            send_client_interaction_attempt(
                transport,
                client_runtime,
                InteractionChannelDto::Faction,
                "Faction",
            );
        }

        if is_key_pressed(KeyCode::E) {
            send_client_interaction_attempt(
                transport,
                client_runtime,
                InteractionChannelDto::Utility,
                "Utility",
            );
        }

        if is_key_pressed(KeyCode::LeftShift) || is_key_pressed(KeyCode::RightShift) {
            send_client_interaction_attempt(
                transport,
                client_runtime,
                InteractionChannelDto::Role,
                "Role",
            );
        }

        let should_check_vote = matches!(
            session.match_state,
            MatchState::Meeting(ref meeting)
                if matches!(meeting.phase, MeetingPhase::Discussion)
        );

        if should_check_vote {
            let current_vote_target = current_local_meeting_vote_target_dto(session);

            if current_vote_target != self.client_last_sent_vote_target {
                send_client_vote_selection(
                    transport,
                    client_runtime,
                    current_vote_target,
                );
                self.client_last_sent_vote_target = current_vote_target;
            }
        } else {
            self.client_last_sent_vote_target = None;
        }
    }

    pub fn send_client_live_voice_frames_if_needed(
        &mut self,
        network_runtime: &mut NetworkRuntime,
        frames: &[VoiceDebugFrameReport],
        context_label: &str,
    ) {
        if frames.is_empty() {
            return;
        }

        let NetworkRuntime::Client(client_runtime) = network_runtime else {
            return;
        };

        if client_runtime.connection_state != ClientConnectionState::Connected {
            return;
        }

        let Some(local_player_id) = client_runtime.local_player_id else {
            return;
        };

        let processed_frames = self
            .client_voice_capture_processor
            .process_frames(frames, context_label, "client");

        let mut summary = LiveVoiceSendSummary::new(local_player_id, frames.len());
        let mut send_jobs = Vec::new();

        for report in processed_frames
            .iter()
            .filter(|report| report.activity.active)
            .take(MAX_LIVE_VOICE_FRAMES_PER_TICK)
        {
            summary.record_active_frame();

            if report.frame.sample_rate_hz != DEFAULT_VOICE_SAMPLE_RATE_HZ {
                summary.record_dropped_frame();
                println!(
                    "[UDP CLIENT] Dropped live voice frame context={} speaker={} unsupported_sample_rate={}Hz expected={}Hz samples={}",
                    context_label,
                    summary.speaker_player_id.value(),
                    report.frame.sample_rate_hz,
                    DEFAULT_VOICE_SAMPLE_RATE_HZ,
                    report.frame.sample_count()
                );
                continue;
            }

            let encoder = self.client_voice_encoder.get_or_insert_with(|| {
                VoiceCodecEncoder::opus_default()
                    .expect("Opus encoder should initialize after Tranche 7-A tests pass")
            });

            let encoded = match encode_voice_report_with_encoder(encoder, report) {
                Ok(encoded) => encoded,
                Err(error) => {
                    summary.record_dropped_frame();
                    println!(
                        "[UDP CLIENT] Dropped live voice frame context={} speaker={} encode_error={} samples={} sample_rate={}Hz",
                        context_label,
                        summary.speaker_player_id.value(),
                        error,
                        report.frame.sample_count(),
                        report.frame.sample_rate_hz
                    );
                    continue;
                }
            };

            let voice_frame_sequence = self.next_client_voice_frame_sequence();

            send_jobs.push(EncodedLiveVoiceSendJob {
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
                    "[UDP CLIENT] Live voice send summary context={} speaker={} source_frames={} active_frames={} sent_packets={} dropped_frames={} payload_bytes={} first_seq={:?} last_seq={:?}",
                    context_label,
                    summary.speaker_player_id.value(),
                    summary.source_frame_count,
                    summary.active_frame_count,
                    summary.sent_packet_count,
                    summary.dropped_frame_count,
                    summary.total_payload_bytes,
                    summary.first_sequence,
                    summary.last_sequence
                );
            }
            return;
        }

        let Some(transport) = self.udp_client_transport.as_ref() else {
            return;
        };

        for job in send_jobs {
            send_live_voice_frame(
                transport,
                client_runtime,
                local_player_id,
                job,
                context_label,
                &mut summary,
            );
        }
    }
}
fn send_live_voice_frame(
    transport: &UdpClientTransport,
    client_runtime: &mut crate::network::runtime::ClientNetworkRuntime,
    local_player_id: NetworkPlayerId,
    job: EncodedLiveVoiceSendJob,
    context_label: &str,
    summary: &mut LiveVoiceSendSummary,
) {
    let payload_format = voice_payload_format_from_codec_kind(job.encoded.kind);
    let payload_len = job.encoded.payload.len();
    let sequence = client_runtime.next_sequence();

    let voice_packet = ClientToHostMessage::VoicePacket(VoicePacketMessage {
        sequence,
        voice_frame_sequence: job.voice_frame_sequence,
        speaker_player_id: local_player_id,
        route_metadata: None,
        payload_format,
        sample_rate_hz: job.encoded.sample_rate_hz,
        frame_ms: job.encoded.frame_ms,
        payload: job.encoded.payload,
    });

    match transport.send_to_host(&voice_packet) {
        Ok(()) => {
            summary.record_sent_packet(sequence, payload_len);
        }
        Err(error) => {
            println!(
                "[UDP CLIENT] Failed to send live VoicePacket context={} speaker={} net_seq={:?} voice_seq={} samples={} sample_rate={}Hz payload_format={:?} payload_bytes={} rms={:.4} peak={:.4}: {:?}",
                context_label,
                local_player_id.value(),
                sequence,
                job.voice_frame_sequence,
                job.sample_count,
                job.encoded.sample_rate_hz,
                payload_format,
                payload_len,
                job.rms,
                job.peak,
                error
            );
        }
    }
}

fn send_client_interaction_attempt(
    transport: &UdpClientTransport,
    client_runtime: &mut crate::network::runtime::ClientNetworkRuntime,
    channel: InteractionChannelDto,
    label: &str,
) {
    let sequence = client_runtime.next_sequence();
    let interaction_attempt = ClientToHostMessage::InteractionAttempt(InteractionAttemptMessage {
        sequence,
        channel,
        target_network_entity_id: None,
        interactable_id: None,
    });

    match transport.send_to_host(&interaction_attempt) {
        Ok(()) => {
            println!("[UDP CLIENT] Sent InteractionAttempt channel={}", label);
        }
        Err(error) => {
            println!(
                "[UDP CLIENT] Failed to send {} InteractionAttempt: {:?}",
                label,
                error
            );
        }
    }
}

fn send_client_vote_selection(
    transport: &UdpClientTransport,
    client_runtime: &mut crate::network::runtime::ClientNetworkRuntime,
    target: Option<crate::network::dto::VoteTargetDto>,
) {
    let sequence = client_runtime.next_sequence();
    let vote_message = ClientToHostMessage::VoteSelection(VoteSelectionMessage {
        sequence,
        target,
    });

    match transport.send_to_host(&vote_message) {
        Ok(()) => {
            println!("[UDP CLIENT] Sent VoteSelection target={:?}", target);
        }
        Err(error) => {
            println!("[UDP CLIENT] Failed to send VoteSelection: {:?}", error);
        }
    }
}

pub(super) fn send_lifecycle_ack(
    transport: &UdpClientTransport,
    sequence: NetworkMessageSequence,
) {
    let ack = ClientToHostMessage::LifecycleAck(crate::network::dto::LifecycleAckMessage {
        sequence,
    });

    match transport.send_to_host(&ack) {
        Ok(()) => {
            println!("[UDP CLIENT] Sent LifecycleAck {:?}", sequence);
        }
        Err(error) => {
            println!(
                "[UDP CLIENT] Failed to send LifecycleAck {:?}: {:?}",
                sequence,
                error
            );
        }
    }
}
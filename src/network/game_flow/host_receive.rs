use std::net::SocketAddr;

use crate::map::grid::GameGrid;
use crate::map::loader::MapData;
use crate::network::dto::{
    ActivityLaunchMessage,
    HeartbeatMessage,
    JoinRequestMessage,
    LifecycleAckMessage,
    MeetingTextChatMessage,
    ReadyToggleMessage,
    VoicePacketMessage,
    VoteSelectionMessage,
};
use crate::network::game_flow::{
    activity_kind_from_dto,
    activity_kind_to_dto,
    interaction_channel_from_dto,
    meeting_chat_recipients_for_sender,
    route_and_forward_voice_packet,
    sanitize_network_chat_text,
    send_reliable_lifecycle_to_player,
    GameNetwork,
    UdpHostClientRecord,
};
use crate::network::ids::NetworkPlayerId;
use crate::network::messages::{
    ClientToHostMessage,
    HostToClientMessage,
};
use crate::network::reliability::{
    ClientMessageKind,
    ClientSequenceDedupe,
    HeartbeatTracker,
    ReliableHostLifecycleTracker,
    ReliableLifecycleKind,
};
use crate::network::runtime::{
    HostNetworkRuntime,
    NetworkRuntime,
};
use crate::network::udp_transport::{
    UdpHostInboundDatagram,
    UdpHostTransport,
};
use crate::network::voice::{
    VoicePacketFreshness,
    VoiceReceiveTracker,
    VoiceRuntime,
};
use crate::rendering::continuous_fov::VisibilityGeometry;
use crate::screens::in_match::{
    append_meeting_chat_message_for_network_player,
    apply_host_activity_completion_for_network_player,
    apply_match_input_to_network_player,
    apply_network_vote_selection,
    execute_host_interaction_attempt_for_network_player,
    network_meeting_chat_sender_is_ghost,
    HostActivityCompletionResult,
    HostInteractionAttemptResult,
    HostVoteSelectionResult,
    MatchSession,
};
use crate::screens::lobby::{
    apply_lobby_input_to_network_player,
    create_network_host_lobby_session,
    ensure_network_lobby_player,
    set_lobby_ready_for_network_player,
    LobbySession,
};
use crate::systems::app_state::MatchState;
use crate::systems::victory::VictoryConfig;

impl GameNetwork {
    pub(super) fn pump_udp_host(
        &mut self,
        network_runtime: &mut NetworkRuntime,
        lobby_session: &mut Option<LobbySession>,
        match_session: &mut Option<MatchSession>,
        lobby_map_data: &MapData,
        match_map_data: &MapData,
        lobby_grid: &GameGrid,
        match_grid: &GameGrid,
        match_visibility_geometry: &VisibilityGeometry,
        victory_config: VictoryConfig,
        now_seconds: f32,
    ) {
        if !matches!(network_runtime, NetworkRuntime::Host(_)) {
            return;
        }

        self.tick_host_rendezvous(now_seconds);
        self.flush_host_rendezvous_outbound();

        let inbound_datagrams = {
            let Some(transport) = self.udp_host_transport.as_mut() else {
                return;
            };

            transport.drain_inbound_datagrams()
        };

        for inbound in inbound_datagrams {
            match inbound {
                Ok(UdpHostInboundDatagram::ClientMessage(received)) => {
                    let NetworkRuntime::Host(host_runtime) = network_runtime else {
                        return;
                    };

                    let GameNetwork {
                        udp_host_transport,
                        udp_host_clients,
                        reliable_host_lifecycle,
                        client_sequence_dedupe,
                        heartbeat_tracker,
                        voice_receive_tracker,
                        voice_runtime,
                        ..
                    } = self;

                    let Some(transport) = udp_host_transport.as_ref() else {
                        return;
                    };

                    handle_udp_client_message(
                        host_runtime,
                        transport,
                        udp_host_clients,
                        reliable_host_lifecycle,
                        client_sequence_dedupe,
                        heartbeat_tracker,
                        voice_receive_tracker,
                        voice_runtime,
                        lobby_session,
                        match_session,
                        lobby_map_data,
                        match_map_data,
                        lobby_grid,
                        match_grid,
                        match_visibility_geometry,
                        victory_config,
                        now_seconds,
                        received.from_addr,
                        received.message,
                    );
                }
                Ok(UdpHostInboundDatagram::PeerPunch(received)) => {
                    println!(
                        "[UDP PUNCH] Host received peer punch from {}: {:?}",
                        received.from_addr,
                        received.message
                    );

                    self.handle_host_peer_punch_from_transport(
                        received.from_addr,
                        received.message,
                        now_seconds,
                    );

                    self.flush_host_rendezvous_outbound();
                }
                Ok(UdpHostInboundDatagram::RendezvousMessage(received)) => {
                    println!(
                        "[RENDEZVOUS CLIENT] Host received rendezvous message from {}: {:?}",
                        received.from_addr,
                        received.message
                    );

                    self.handle_host_rendezvous_message_from_transport(
                        received.from_addr,
                        received.message,
                        now_seconds,
                    );

                    self.flush_host_rendezvous_outbound();
                }
                Ok(UdpHostInboundDatagram::UnexpectedHostMessage(received)) => {
                    println!(
                        "[UDP HOST] Ignoring unexpected HostToClient datagram from {}: {:?}",
                        received.from_addr,
                        received.message
                    );
                }
                Ok(UdpHostInboundDatagram::UnexpectedGameToRendezvousMessage(received)) => {
                    println!(
                        "[UDP HOST] Ignoring unexpected GameToRendezvous datagram from {}: {:?}",
                        received.from_addr,
                        received.message
                    );
                }
                Err(error) => {
                    println!("[UDP HOST] Receive error: {:?}", error);
                }
            }
        }

        self.tick_host_rendezvous(now_seconds);
        self.flush_host_rendezvous_outbound();
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_udp_client_message(
    host_runtime: &mut HostNetworkRuntime,
    transport: &UdpHostTransport,
    udp_host_clients: &mut Vec<UdpHostClientRecord>,
    reliable_host_lifecycle: &mut ReliableHostLifecycleTracker,
    client_sequence_dedupe: &mut ClientSequenceDedupe,
    heartbeat_tracker: &mut HeartbeatTracker,
    voice_receive_tracker: &mut VoiceReceiveTracker,
    voice_runtime: &mut VoiceRuntime,
    lobby_session: &mut Option<LobbySession>,
    match_session: &mut Option<MatchSession>,
    lobby_map_data: &MapData,
    match_map_data: &MapData,
    lobby_grid: &GameGrid,
    match_grid: &GameGrid,
    match_visibility_geometry: &VisibilityGeometry,
    victory_config: VictoryConfig,
    now_seconds: f32,
    from_addr: SocketAddr,
    message: ClientToHostMessage,
) {
    match message {
        ClientToHostMessage::JoinRequest(request) => {
            handle_join_request(
                host_runtime,
                transport,
                udp_host_clients,
                lobby_session,
                lobby_map_data,
                from_addr,
                request,
            );
        }
        ClientToHostMessage::LifecycleAck(ack) => {
            handle_lifecycle_ack(
                udp_host_clients,
                reliable_host_lifecycle,
                from_addr,
                ack,
            );
        }
        ClientToHostMessage::InputState(input) => {
            let Some(network_player_id) =
                network_player_id_for_udp_addr(udp_host_clients, from_addr)
            else {
                println!(
                    "[UDP HOST] Ignoring InputState from unknown client addr {}",
                    from_addr
                );
                return;
            };

            if !client_sequence_dedupe.accept(
                network_player_id,
                ClientMessageKind::InputState,
                input.sequence,
            ) {
                return;
            }

            if let Some(session) = match_session.as_mut() {
                let applied = apply_match_input_to_network_player(
                    session,
                    network_player_id,
                    &input,
                    match_grid,
                );

                if !applied {
                    println!(
                        "[UDP HOST] Could not apply match InputState for NetworkPlayerId {}",
                        network_player_id.value()
                    );
                }

                return;
            }

            let Some(session) = lobby_session.as_mut() else {
                return;
            };

            let applied = apply_lobby_input_to_network_player(
                session,
                network_player_id,
                &input,
                lobby_grid,
            );

            if !applied {
                println!(
                    "[UDP HOST] Could not apply lobby InputState for NetworkPlayerId {}",
                    network_player_id.value()
                );
            }
        }
        ClientToHostMessage::ReadyToggle(ready) => {
            handle_ready_toggle(
                udp_host_clients,
                client_sequence_dedupe,
                lobby_session,
                from_addr,
                ready,
            );
        }
        ClientToHostMessage::InteractionAttempt(attempt) => {
            let Some(network_player_id) =
                network_player_id_for_udp_addr(udp_host_clients, from_addr)
            else {
                println!(
                    "[UDP HOST] Ignoring InteractionAttempt from unknown client addr {}",
                    from_addr
                );
                return;
            };

            if !client_sequence_dedupe.accept(
                network_player_id,
                ClientMessageKind::InteractionAttempt,
                attempt.sequence,
            ) {
                return;
            }

            let Some(session) = match_session.as_mut() else {
                println!(
                    "[UDP HOST] Ignoring InteractionAttempt from player {} because no match session is active",
                    network_player_id.value()
                );
                return;
            };

            let channel = interaction_channel_from_dto(attempt.channel);

            let result = execute_host_interaction_attempt_for_network_player(
                session,
                network_player_id,
                channel,
                match_map_data,
                match_grid,
                match_visibility_geometry,
                victory_config,
            );

            match result {
                HostInteractionAttemptResult::Dispatched {
                    network_player_id,
                    entity_id,
                    channel,
                    action_result,
                } => {
                    println!(
                        "[UDP HOST] InteractionDispatched player={} entity={} channel={:?} result={:?}",
                        network_player_id.value(),
                        entity_id,
                        channel,
                        action_result
                    );

                    if let crate::entities::slot_result::SlotActionResult::LaunchActivity { spec } =
                        action_result
                    {
                        send_activity_launch_to_network_player(
                            transport,
                            udp_host_clients,
                            network_player_id,
                            ActivityLaunchMessage {
                                kind: activity_kind_to_dto(spec.kind),
                                object_id: spec.object_id,
                                activity_type: spec.activity_type,
                            },
                        );
                    }
                }
                HostInteractionAttemptResult::Rejected {
                    network_player_id,
                    channel,
                    reason,
                } => {
                    println!(
                        "[UDP HOST] InteractionRejected player={} channel={:?} reason={}",
                        network_player_id.value(),
                        channel,
                        reason
                    );
                }
            }
        }
        ClientToHostMessage::ActivityCompletion(completion) => {
            let Some(network_player_id) =
                network_player_id_for_udp_addr(udp_host_clients, from_addr)
            else {
                println!(
                    "[UDP HOST] Ignoring ActivityCompletion from unknown client addr {}",
                    from_addr
                );
                return;
            };

            if !client_sequence_dedupe.accept(
                network_player_id,
                ClientMessageKind::ActivityCompletion,
                completion.sequence,
            ) {
                return;
            }

            let Some(session) = match_session.as_mut() else {
                println!(
                    "[UDP HOST] Ignoring ActivityCompletion from player {} because no match session is active",
                    network_player_id.value()
                );
                return;
            };

            match apply_host_activity_completion_for_network_player(
                session,
                network_player_id,
                activity_kind_from_dto(completion.kind),
                &completion.object_id,
                &completion.activity_type,
                match_map_data,
                victory_config,
            ) {
                HostActivityCompletionResult::Completed {
                    network_player_id,
                    entity_id,
                    object_id,
                    list_completed,
                } => {
                    println!(
                        "[UDP HOST] ActivityCompleted player={} entity={} object={} list_completed={}",
                        network_player_id.value(),
                        entity_id,
                        object_id,
                        list_completed
                    );
                }
                HostActivityCompletionResult::Rejected {
                    network_player_id,
                    reason,
                } => {
                    println!(
                        "[UDP HOST] ActivityCompletionRejected player={} reason={}",
                        network_player_id.value(),
                        reason
                    );
                }
            }
        }
        ClientToHostMessage::VoteSelection(vote_selection) => {
            handle_vote_selection(
                udp_host_clients,
                client_sequence_dedupe,
                match_session,
                from_addr,
                vote_selection,
            );
        }
        ClientToHostMessage::MeetingTextChat(chat) => {
            handle_meeting_text_chat(
                transport,
                udp_host_clients,
                reliable_host_lifecycle,
                client_sequence_dedupe,
                match_session,
                now_seconds,
                from_addr,
                chat,
            );
        }
        ClientToHostMessage::VoicePacket(voice_packet) => {
            println!(
                "[UDP HOST] VoicePacket decoded from addr={} net_seq={:?} voice_seq={} client_claimed_speaker={} payload_format={:?} sample_rate={}Hz frame_ms={} payload_bytes={} route_metadata={:?}",
                from_addr,
                voice_packet.sequence,
                voice_packet.voice_frame_sequence,
                voice_packet.speaker_player_id.value(),
                voice_packet.payload_format,
                voice_packet.sample_rate_hz,
                voice_packet.frame_ms,
                voice_packet.payload.len(),
                voice_packet.route_metadata
            );

            handle_voice_packet(
                transport,
                udp_host_clients,
                voice_receive_tracker,
                voice_runtime,
                lobby_session.as_ref(),
                match_session.as_ref(),
                lobby_grid,
                match_grid,
                from_addr,
                voice_packet,
                now_seconds,
            );
        }
        ClientToHostMessage::Heartbeat(heartbeat) => {
            handle_heartbeat(
                udp_host_clients,
                client_sequence_dedupe,
                heartbeat_tracker,
                now_seconds,
                from_addr,
                heartbeat,
            );
        }
    }
}

fn handle_join_request(
    host_runtime: &mut HostNetworkRuntime,
    transport: &UdpHostTransport,
    udp_host_clients: &mut Vec<UdpHostClientRecord>,
    lobby_session: &mut Option<LobbySession>,
    lobby_map_data: &MapData,
    from_addr: SocketAddr,
    request: JoinRequestMessage,
) {
    println!(
        "[UDP HOST] JoinRequest from {} as '{}'",
        from_addr,
        request.requested_name
    );

    match host_runtime.handle_join_request(&request) {
        Ok(accepted) => {
            register_or_update_udp_host_client(
                udp_host_clients,
                accepted.assigned_player_id,
                from_addr,
            );

            if lobby_session.is_none() {
                *lobby_session = Some(create_network_host_lobby_session(lobby_map_data));
            }

            if let Some(session) = lobby_session.as_mut() {
                ensure_network_lobby_player(
                    session,
                    lobby_map_data,
                    accepted.assigned_player_id,
                    request.requested_name.trim().to_string(),
                    false,
                    false,
                );
            }

            let response = HostToClientMessage::JoinAccepted(accepted.clone());

            match transport.send_to_client(from_addr, &response) {
                Ok(()) => {
                    println!(
                        "[UDP HOST] JoinAccepted sent to {} as {:?}. Players now: {}. UDP clients: {}",
                        from_addr,
                        accepted.assigned_player_id,
                        host_runtime.player_count(),
                        udp_host_clients.len()
                    );
                }
                Err(error) => {
                    println!("[UDP HOST] Failed to send JoinAccepted: {:?}", error);
                }
            }
        }
        Err(rejected) => {
            let response = HostToClientMessage::JoinRejected(rejected.clone());

            match transport.send_to_client(from_addr, &response) {
                Ok(()) => {
                    println!(
                        "[UDP HOST] JoinRejected sent to {}: {}",
                        from_addr,
                        rejected.reason
                    );
                }
                Err(error) => {
                    println!("[UDP HOST] Failed to send JoinRejected: {:?}", error);
                }
            }
        }
    }
}

fn handle_lifecycle_ack(
    udp_host_clients: &[UdpHostClientRecord],
    reliable_host_lifecycle: &mut ReliableHostLifecycleTracker,
    from_addr: SocketAddr,
    ack: LifecycleAckMessage,
) {
    let Some(network_player_id) =
        network_player_id_for_udp_addr(udp_host_clients, from_addr)
    else {
        println!(
            "[UDP HOST] Ignoring LifecycleAck from unknown client addr {}",
            from_addr
        );
        return;
    };

    let acknowledged = reliable_host_lifecycle.acknowledge(
        network_player_id,
        ack.sequence,
    );

    if acknowledged {
        println!(
            "[UDP HOST] LifecycleAck {:?} accepted from player {}",
            ack.sequence,
            network_player_id.value()
        );
    } else {
        println!(
            "[UDP HOST] LifecycleAck {:?} from player {} had no pending event",
            ack.sequence,
            network_player_id.value()
        );
    }
}

fn handle_ready_toggle(
    udp_host_clients: &[UdpHostClientRecord],
    client_sequence_dedupe: &mut ClientSequenceDedupe,
    lobby_session: &mut Option<LobbySession>,
    from_addr: SocketAddr,
    ready: ReadyToggleMessage,
) {
    let Some(network_player_id) =
        network_player_id_for_udp_addr(udp_host_clients, from_addr)
    else {
        println!(
            "[UDP HOST] Ignoring ReadyToggle from unknown client addr {}",
            from_addr
        );
        return;
    };

    if !client_sequence_dedupe.accept(
        network_player_id,
        ClientMessageKind::ReadyToggle,
        ready.sequence,
    ) {
        return;
    }

    if let Some(session) = lobby_session.as_mut() {
        set_lobby_ready_for_network_player(
            session,
            network_player_id,
            ready.is_ready,
        );
    }
}

fn handle_vote_selection(
    udp_host_clients: &[UdpHostClientRecord],
    client_sequence_dedupe: &mut ClientSequenceDedupe,
    match_session: &mut Option<MatchSession>,
    from_addr: SocketAddr,
    vote_selection: VoteSelectionMessage,
) {
    let Some(network_player_id) =
        network_player_id_for_udp_addr(udp_host_clients, from_addr)
    else {
        println!(
            "[UDP HOST] Ignoring VoteSelection from unknown client addr {}",
            from_addr
        );
        return;
    };

    if !client_sequence_dedupe.accept(
        network_player_id,
        ClientMessageKind::VoteSelection,
        vote_selection.sequence,
    ) {
        return;
    }

    let Some(session) = match_session.as_mut() else {
        println!(
            "[UDP HOST] Ignoring VoteSelection from player {} because no match session is active",
            network_player_id.value()
        );
        return;
    };

    match apply_network_vote_selection(
        session,
        network_player_id,
        vote_selection.target,
    ) {
        HostVoteSelectionResult::Recorded {
            voter_network_player_id,
            target,
        } => {
            println!(
                "[UDP HOST] VoteRecorded voter={} target={:?}",
                voter_network_player_id.value(),
                target
            );
        }
        HostVoteSelectionResult::Rejected {
            voter_network_player_id,
            reason,
        } => {
            println!(
                "[UDP HOST] VoteRejected voter={} reason={}",
                voter_network_player_id.value(),
                reason
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_meeting_text_chat(
    transport: &UdpHostTransport,
    udp_host_clients: &[UdpHostClientRecord],
    reliable_host_lifecycle: &mut ReliableHostLifecycleTracker,
    client_sequence_dedupe: &mut ClientSequenceDedupe,
    match_session: &mut Option<MatchSession>,
    now_seconds: f32,
    from_addr: SocketAddr,
    chat: MeetingTextChatMessage,
) {
    let Some(network_player_id) =
        network_player_id_for_udp_addr(udp_host_clients, from_addr)
    else {
        println!(
            "[UDP HOST] Ignoring MeetingTextChat from unknown client addr {}",
            from_addr
        );
        return;
    };

    if !client_sequence_dedupe.accept(
        network_player_id,
        ClientMessageKind::MeetingTextChat,
        chat.sequence,
    ) {
        return;
    }

    let Some(session) = match_session.as_mut() else {
        println!(
            "[UDP HOST] Ignoring MeetingTextChat from player {} because no match session is active",
            network_player_id.value()
        );
        return;
    };

    if !matches!(session.match_state, MatchState::Meeting(_)) {
        println!(
            "[UDP HOST] Ignoring MeetingTextChat from player {} because match is not in meeting",
            network_player_id.value()
        );
        return;
    }

    let sanitized = sanitize_network_chat_text(&chat.text);

    if sanitized.is_empty() {
        return;
    }

    let sender_is_ghost =
        network_meeting_chat_sender_is_ghost(session, network_player_id)
            .unwrap_or(true);

    if !append_meeting_chat_message_for_network_player(
        session,
        network_player_id,
        sanitized.clone(),
    ) {
        println!(
            "[UDP HOST] Failed to append MeetingTextChat from player {}",
            network_player_id.value()
        );
        return;
    }

    let recipients =
        meeting_chat_recipients_for_sender(session, udp_host_clients, sender_is_ghost);

    for recipient in recipients {
        let sequence = reliable_host_lifecycle.next_sequence();

        let message = HostToClientMessage::TextChatBroadcast(
            crate::network::dto::TextChatBroadcastMessage {
                sequence,
                sender_player_id: network_player_id,
                text: sanitized.clone(),
            },
        );

        send_reliable_lifecycle_to_player(
            transport,
            udp_host_clients,
            reliable_host_lifecycle,
            recipient,
            sequence,
            ReliableLifecycleKind::MeetingTextChat,
            message,
            now_seconds,
        );
    }
}

fn handle_voice_packet(
    transport: &UdpHostTransport,
    udp_host_clients: &[UdpHostClientRecord],
    voice_receive_tracker: &mut VoiceReceiveTracker,
    voice_runtime: &mut VoiceRuntime,
    lobby_session: Option<&LobbySession>,
    match_session: Option<&MatchSession>,
    lobby_grid: &GameGrid,
    match_grid: &GameGrid,
    from_addr: SocketAddr,
    voice_packet: VoicePacketMessage,
    now_seconds: f32,
) {
    println!(
        "[UDP HOST] VoicePacket known UDP clients: count={}",
        udp_host_clients.len()
    );

    for client in udp_host_clients {
        println!(
            "[UDP HOST] VoicePacket known client player={} addr={}",
            client.player_id.value(),
            client.addr
        );
    }

    let Some(network_player_id) =
        network_player_id_for_udp_addr(udp_host_clients, from_addr)
    else {
        println!(
            "[UDP HOST] Ignoring VoicePacket from unknown client addr {}",
            from_addr
        );
        return;
    };

    println!(
        "[UDP HOST] VoicePacket addr={} mapped to NetworkPlayerId {}",
        from_addr,
        network_player_id.value()
    );

    let freshness = voice_receive_tracker.check_and_record(
        network_player_id,
        voice_packet.voice_frame_sequence,
    );

    println!(
        "[UDP HOST] VoicePacket freshness speaker={} net_seq={:?} voice_seq={} result={:?}",
        network_player_id.value(),
        voice_packet.sequence,
        voice_packet.voice_frame_sequence,
        freshness
    );

    if freshness != VoicePacketFreshness::Accepted {
        println!(
            "[UDP HOST] Dropping {:?} VoicePacket from player {} net_seq={:?} voice_seq={}",
            freshness,
            network_player_id.value(),
            voice_packet.sequence,
            voice_packet.voice_frame_sequence
        );
        return;
    }

    let authoritative_packet = VoicePacketMessage {
        sequence: voice_packet.sequence,
        voice_frame_sequence: voice_packet.voice_frame_sequence,
        speaker_player_id: network_player_id,
        route_metadata: None,
        payload_format: voice_packet.payload_format,
        sample_rate_hz: voice_packet.sample_rate_hz,
        frame_ms: voice_packet.frame_ms,
        payload: voice_packet.payload,
    };

    println!(
        "[UDP HOST] VoicePacket accepted; routing authoritative speaker={} net_seq={:?} voice_seq={} payload_bytes={}",
        authoritative_packet.speaker_player_id.value(),
        authoritative_packet.sequence,
        authoritative_packet.voice_frame_sequence,
        authoritative_packet.payload.len()
    );

    route_and_forward_voice_packet(
        transport,
        udp_host_clients,
        voice_runtime,
        lobby_session,
        match_session,
        lobby_grid,
        match_grid,
        authoritative_packet,
        now_seconds,
    );
}

fn handle_heartbeat(
    udp_host_clients: &[UdpHostClientRecord],
    client_sequence_dedupe: &mut ClientSequenceDedupe,
    heartbeat_tracker: &mut HeartbeatTracker,
    now_seconds: f32,
    from_addr: SocketAddr,
    heartbeat: HeartbeatMessage,
) {
    let Some(network_player_id) =
        network_player_id_for_udp_addr(udp_host_clients, from_addr)
    else {
        println!(
            "[UDP HOST] Ignoring Heartbeat from unknown client addr {}",
            from_addr
        );
        return;
    };

    if !client_sequence_dedupe.accept(
        network_player_id,
        ClientMessageKind::Heartbeat,
        heartbeat.sequence,
    ) {
        return;
    }

    heartbeat_tracker.record_client_heard(network_player_id, now_seconds);

    println!(
        "[UDP HOST] Heartbeat received from player {} seq={:?} client_time={:.2}",
        network_player_id.value(),
        heartbeat.sequence,
        heartbeat.sender_time_seconds
    );
}

fn send_activity_launch_to_network_player(
    transport: &UdpHostTransport,
    udp_host_clients: &[UdpHostClientRecord],
    network_player_id: NetworkPlayerId,
    launch: ActivityLaunchMessage,
) {
    let Some(client) = udp_host_clients
        .iter()
        .find(|client| client.player_id == network_player_id)
    else {
        println!(
            "[UDP HOST] Could not send ActivityLaunch: no UDP client for player {}",
            network_player_id.value()
        );
        return;
    };

    let message = HostToClientMessage::ActivityLaunch(launch);

    match transport.send_to_client(client.addr, &message) {
        Ok(()) => {
            println!(
                "[UDP HOST] Sent ActivityLaunch to player {}",
                network_player_id.value()
            );
        }
        Err(error) => {
            println!(
                "[UDP HOST] Failed to send ActivityLaunch to player {}: {:?}",
                network_player_id.value(),
                error
            );
        }
    }
}

fn register_or_update_udp_host_client(
    udp_host_clients: &mut Vec<UdpHostClientRecord>,
    player_id: NetworkPlayerId,
    addr: SocketAddr,
) {
    if let Some(existing) = udp_host_clients
        .iter_mut()
        .find(|client| client.player_id == player_id)
    {
        existing.addr = addr;
        return;
    }

    udp_host_clients.push(UdpHostClientRecord {
        player_id,
        addr,
    });
}

fn network_player_id_for_udp_addr(
    udp_host_clients: &[UdpHostClientRecord],
    addr: SocketAddr,
) -> Option<NetworkPlayerId> {
    udp_host_clients
        .iter()
        .find(|client| client.addr == addr)
        .map(|client| client.player_id)
}

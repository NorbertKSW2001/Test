use crate::map::loader::MapData;
use crate::network::apply_snapshot::{
    apply_lobby_snapshot,
    apply_match_snapshot,
};
use crate::network::game_flow::{
    apply_host_role_pool_from_snapshot,
    send_lifecycle_ack,
    ClientNetworkPumpOutcome,
    GameNetwork,
};
use crate::network::messages::HostToClientMessage;
use crate::network::reliability::ReliableLifecycleKind;
use crate::network::runtime::{
    ClientConnectionState,
    NetworkRuntime,
};
use crate::screens::in_match::{
    append_meeting_chat_message_for_network_player,
    apply_remote_activity_launch,
    create_client_match_session_from_start_match,
    push_match_snapshot_interpolation_samples,
    MatchSession,
};
use crate::screens::lobby::{
    create_network_client_lobby_session,
    push_lobby_snapshot_interpolation_samples,
    set_lobby_local_player_from_network_player_id,
    LobbySession,
};
use crate::screens::main_menu::MainMenuState;
use crate::systems::match_setup::HostRolePool;

impl GameNetwork {
    pub(super) fn pump_udp_client(
        &mut self,
        network_runtime: &mut NetworkRuntime,
        main_menu_state: &mut MainMenuState,
        lobby_session: &mut Option<LobbySession>,
        match_session: &mut Option<MatchSession>,
        lobby_map_data: &MapData,
        match_map_data: &MapData,
        host_role_pool: &mut HostRolePool,
        now_seconds: f32,
    ) -> ClientNetworkPumpOutcome {
        let mut outcome = ClientNetworkPumpOutcome::default();

        let inbound_messages = {
            let Some(transport) = self.udp_client_transport.as_mut() else {
                return outcome;
            };

            transport.drain_host_messages()
        };

        let NetworkRuntime::Client(client_runtime) = network_runtime else {
            return outcome;
        };

        for inbound in inbound_messages {
            match inbound {
                Ok(received) => match received.message {
                    HostToClientMessage::JoinAccepted(accepted) => {
                        client_runtime.apply_join_accepted(&accepted);

                        println!(
                            "[UDP CLIENT] JoinAccepted from {}. Assigned {:?}",
                            received.from_addr,
                            accepted.assigned_player_id
                        );

                        main_menu_state.set_status_message(format!(
                            "Connected over localhost UDP as player {}.",
                            accepted.assigned_player_id.value()
                        ));

                        outcome.joined_lobby = true;
                    }
                    HostToClientMessage::JoinRejected(rejected) => {
                        client_runtime.apply_join_rejected_with_reason(&rejected);

                        println!(
                            "[UDP CLIENT] JoinRejected from {}: {}",
                            received.from_addr,
                            rejected.reason
                        );

                        main_menu_state.set_status_message(format!(
                            "Join rejected: {}",
                            rejected.reason
                        ));
                    }
                    HostToClientMessage::LobbySnapshot(snapshot) => {
                        if match_session.is_some() {
                            println!(
                                "[UDP CLIENT] LobbySnapshot received while in match — correcting to lobby"
                            );

                            *match_session = None;
                            self.reset_match_start_guard();
                            outcome.returned_to_lobby = true;
                        }

                        if lobby_session.is_none() {
                            *lobby_session = Some(create_network_client_lobby_session(lobby_map_data));
                        }

                        if let Some(session) = lobby_session.as_mut() {
                            match apply_lobby_snapshot(session, &snapshot) {
                                Ok(()) => {
                                    apply_host_role_pool_from_snapshot(
                                        host_role_pool,
                                        &snapshot.host_role_pool,
                                    );

                                    push_lobby_snapshot_interpolation_samples(
                                        session,
                                        &snapshot,
                                        now_seconds,
                                    );

                                    if let Some(local_network_player_id) =
                                        client_runtime.local_player_id
                                    {
                                        set_lobby_local_player_from_network_player_id(
                                            session,
                                            local_network_player_id,
                                        );
                                    }
                                }
                                Err(error) => {
                                    println!(
                                        "[UDP CLIENT] Failed to apply LobbySnapshot: {:?}",
                                        error
                                    );
                                }
                            }
                        }
                    }
                    HostToClientMessage::StartMatch(start_match) => {
                        if let Some(transport) = self.udp_client_transport.as_ref() {
                            send_lifecycle_ack(
                                transport,
                                start_match.lifecycle_sequence,
                            );
                        }

                        if !self.reliable_client_lifecycle.mark_applied(
                            start_match.lifecycle_sequence,
                            ReliableLifecycleKind::StartMatch,
                        ) {
                            println!(
                                "[UDP CLIENT] Duplicate StartMatch lifecycle {:?} acked and ignored",
                                start_match.lifecycle_sequence
                            );
                            continue;
                        }

                        let Some(local_player_id) = client_runtime.local_player_id else {
                            println!(
                                "[UDP CLIENT] Ignoring StartMatch: client has no assigned NetworkPlayerId"
                            );
                            continue;
                        };

                        if start_match.local_player_id != local_player_id {
                            println!(
                                "[UDP CLIENT] Ignoring StartMatch for NetworkPlayerId {}; local is {}",
                                start_match.local_player_id.value(),
                                local_player_id.value()
                            );
                            continue;
                        }

                        println!(
                            "[UDP CLIENT] StartMatch received from {} for map '{}' as player {}",
                            received.from_addr,
                            start_match.match_map_id,
                            local_player_id.value()
                        );

                        *match_session = Some(create_client_match_session_from_start_match(
                            match_map_data,
                            &start_match,
                        ));

                        self.client_last_sent_vote_target = None;
                        outcome.started_match = true;
                    }
                    HostToClientMessage::MatchSnapshot(snapshot) => {
                        let Some(session) = match_session.as_mut() else {
                            continue;
                        };

                        match apply_match_snapshot(session, &snapshot) {
                            Ok(()) => {
                                push_match_snapshot_interpolation_samples(
                                    session,
                                    &snapshot,
                                    now_seconds,
                                );
                            }
                            Err(error) => {
                                println!(
                                    "[UDP CLIENT] Failed to apply MatchSnapshot: {:?}",
                                    error
                                );
                            }
                        }
                    }
                    HostToClientMessage::TextChatBroadcast(chat) => {
                        if let Some(transport) = self.udp_client_transport.as_ref() {
                            send_lifecycle_ack(transport, chat.sequence);
                        }

                        if !self.reliable_client_lifecycle.mark_applied(
                            chat.sequence,
                            ReliableLifecycleKind::MeetingTextChat,
                        ) {
                            println!(
                                "[UDP CLIENT] Duplicate TextChatBroadcast {:?} acked and ignored",
                                chat.sequence
                            );
                            continue;
                        }

                        let Some(session) = match_session.as_mut() else {
                            continue;
                        };

                        if !append_meeting_chat_message_for_network_player(
                            session,
                            chat.sender_player_id,
                            chat.text,
                        ) {
                            println!(
                                "[UDP CLIENT] Failed to append TextChatBroadcast from player {}",
                                chat.sender_player_id.value()
                            );
                        }
                    }
                    HostToClientMessage::ActivityLaunch(activity_launch) => {
                        let Some(session) = match_session.as_mut() else {
                            continue;
                        };

                        apply_remote_activity_launch(session, &activity_launch);
                    }
                    HostToClientMessage::ReturnToLobby(return_to_lobby) => {
                        if let Some(transport) = self.udp_client_transport.as_ref() {
                            send_lifecycle_ack(
                                transport,
                                return_to_lobby.lifecycle_sequence,
                            );
                        }

                        if !self.reliable_client_lifecycle.mark_applied(
                            return_to_lobby.lifecycle_sequence,
                            ReliableLifecycleKind::ReturnToLobby,
                        ) {
                            println!(
                                "[UDP CLIENT] Duplicate ReturnToLobby lifecycle {:?} acked and ignored",
                                return_to_lobby.lifecycle_sequence
                            );
                            continue;
                        }

                        println!(
                            "[UDP CLIENT] ReturnToLobby received from {}: {:?}",
                            received.from_addr,
                            return_to_lobby.reason
                        );

                        *match_session = None;

                        if lobby_session.is_none() {
                            *lobby_session = Some(create_network_client_lobby_session(lobby_map_data));
                        }

                        if let Some(session) = lobby_session.as_mut() {
                            session.reset_after_match(lobby_map_data);
                        }

                        self.reset_match_start_guard();
                        outcome.returned_to_lobby = true;
                    }
                    HostToClientMessage::VoicePacket(voice_packet) => {
                        let record_result = self
                            .voice_runtime
                            .record_incoming_packet(voice_packet, now_seconds);

                        println!(
                            "[UDP CLIENT] VoicePacket from player {} net_seq={:?} voice_seq={} freshness={:?} queued={} route={:?} bytes={}",
                            record_result.speaker_player_id.value(),
                            record_result.sequence,
                            record_result.voice_frame_sequence,
                            record_result.freshness,
                            record_result.queued,
                            record_result.route_metadata,
                            record_result.payload_len
                        );
                    }
                    HostToClientMessage::Heartbeat(heartbeat) => {
                        self.heartbeat_tracker.record_host_heard(now_seconds);

                        println!(
                            "[UDP CLIENT] Heartbeat received from host seq={:?} host_time={:.2}",
                            heartbeat.sequence,
                            heartbeat.sender_time_seconds
                        );
                    }
                    other => {
                        println!(
                            "[UDP CLIENT] Ignoring unsupported network message: {:?}",
                            other
                        );
                    }
                },
                Err(error) => {
                    println!("[UDP CLIENT] Receive error: {:?}", error);

                    client_runtime.connection_state = ClientConnectionState::ConnectionFailed;

                    main_menu_state.set_status_message(
                        "UDP receive error. See console for details.",
                    );
                }
            }
        }

        outcome
    }
}
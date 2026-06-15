use crate::network::dto::TextChatBroadcastMessage;
use crate::network::game_flow::{
    sanitize_network_chat_text,
    send_reliable_lifecycle_to_player,
    GameNetwork,
    UdpHostClientRecord,
};
use crate::network::ids::NetworkPlayerId;
use crate::network::messages::HostToClientMessage;
use crate::network::reliability::ReliableLifecycleKind;
use crate::network::runtime::NetworkRuntime;
use crate::screens::in_match::{
    network_meeting_chat_sender_is_ghost,
    take_pending_local_meeting_chat,
    MatchSession,
};
use crate::systems::app_state::MatchState;

impl GameNetwork {
    pub(super) fn process_host_local_meeting_chat(
        &mut self,
        network_runtime: &NetworkRuntime,
        match_session: &mut Option<MatchSession>,
        now_seconds: f32,
    ) {
        if !matches!(network_runtime, NetworkRuntime::Host(_)) {
            return;
        }

        let Some(session) = match_session.as_mut() else {
            return;
        };

        if !matches!(session.match_state, MatchState::Meeting(_)) {
            while take_pending_local_meeting_chat(session).is_some() {}
            return;
        }

        let Some(sender_network_player_id) = session
            .network_entity_map
            .network_player_for_local_entity(session.local_player_id)
        else {
            while take_pending_local_meeting_chat(session).is_some() {}
            return;
        };

        let GameNetwork {
            udp_host_transport,
            udp_host_clients,
            reliable_host_lifecycle,
            ..
        } = self;

        let Some(transport) = udp_host_transport.as_ref() else {
            while take_pending_local_meeting_chat(session).is_some() {}
            return;
        };

        while let Some(text) = take_pending_local_meeting_chat(session) {
            let sanitized = sanitize_network_chat_text(&text);

            if sanitized.is_empty() {
                continue;
            }

            let sender_is_ghost =
                network_meeting_chat_sender_is_ghost(session, sender_network_player_id)
                    .unwrap_or(true);

            let recipients =
                meeting_chat_recipients_for_sender(session, udp_host_clients, sender_is_ghost);

            for recipient in recipients {
                let sequence = reliable_host_lifecycle.next_sequence();

                let message = HostToClientMessage::TextChatBroadcast(TextChatBroadcastMessage {
                    sequence,
                    sender_player_id: sender_network_player_id,
                    text: sanitized.clone(),
                });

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
    }
}

pub(super) fn meeting_chat_recipients_for_sender(
    session: &MatchSession,
    udp_host_clients: &[UdpHostClientRecord],
    sender_is_ghost: bool,
) -> Vec<NetworkPlayerId> {
    udp_host_clients
        .iter()
        .filter_map(|client| {
            if !sender_is_ghost {
                return Some(client.player_id);
            }

            let recipient_is_ghost =
                network_meeting_chat_sender_is_ghost(session, client.player_id)
                    .unwrap_or(false);

            if recipient_is_ghost {
                Some(client.player_id)
            } else {
                None
            }
        })
        .collect()
}
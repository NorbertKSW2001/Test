use crate::network::dto::{
    ReturnToLobbyMessage,
    ReturnToLobbyReasonDto,
};
use crate::network::game_flow::{
    GameNetwork,
    UdpHostClientRecord,
};
use crate::network::ids::{
    NetworkMessageSequence,
    NetworkPlayerId,
};
use crate::network::messages::HostToClientMessage;
use crate::network::reliability::{
    ReliableHostLifecycleTracker,
    ReliableLifecycleKind,
};
use crate::network::runtime::NetworkRuntime;
use crate::network::udp_transport::UdpHostTransport;

impl GameNetwork {
    pub fn broadcast_return_to_lobby(
        &mut self,
        network_runtime: &NetworkRuntime,
        reason: ReturnToLobbyReasonDto,
        now_seconds: f32,
    ) {
        if !matches!(network_runtime, NetworkRuntime::Host(_)) {
            return;
        }

        let GameNetwork {
            udp_host_transport,
            udp_host_clients,
            reliable_host_lifecycle,
            ..
        } = self;

        let Some(transport) = udp_host_transport.as_ref() else {
            return;
        };

        if udp_host_clients.is_empty() {
            return;
        }

        let recipients: Vec<NetworkPlayerId> = udp_host_clients
            .iter()
            .map(|client| client.player_id)
            .collect();

        for recipient in recipients {
            let lifecycle_sequence = reliable_host_lifecycle.next_sequence();

            let message = HostToClientMessage::ReturnToLobby(ReturnToLobbyMessage {
                lifecycle_sequence,
                reason,
            });

            send_reliable_lifecycle_to_player(
                transport,
                udp_host_clients,
                reliable_host_lifecycle,
                recipient,
                lifecycle_sequence,
                ReliableLifecycleKind::ReturnToLobby,
                message,
                now_seconds,
            );
        }
    }

    pub(super) fn retry_pending_reliable_lifecycle_events(&mut self, now_seconds: f32) {
        let GameNetwork {
            udp_host_transport,
            udp_host_clients,
            reliable_host_lifecycle,
            ..
        } = self;

        let Some(transport) = udp_host_transport.as_ref() else {
            return;
        };

        let retries = reliable_host_lifecycle.due_retries(now_seconds);

        for (recipient, message) in retries {
            let sent = send_host_message_to_network_player(
                transport,
                udp_host_clients,
                recipient,
                &message,
            );

            if sent {
                println!(
                    "[UDP HOST] Retried reliable lifecycle message to player {}",
                    recipient.value()
                );
            }
        }
    }
}

pub(super) fn send_reliable_lifecycle_to_player(
    transport: &UdpHostTransport,
    udp_host_clients: &[UdpHostClientRecord],
    reliable_host_lifecycle: &mut ReliableHostLifecycleTracker,
    recipient: NetworkPlayerId,
    sequence: NetworkMessageSequence,
    kind: ReliableLifecycleKind,
    message: HostToClientMessage,
    now_seconds: f32,
) {
    let sent = send_host_message_to_network_player(
        transport,
        udp_host_clients,
        recipient,
        &message,
    );

    if sent {
        println!(
            "[UDP HOST] Reliable lifecycle {:?} {:?} sent to player {}",
            kind,
            sequence,
            recipient.value()
        );
    } else {
        println!(
            "[UDP HOST] Reliable lifecycle {:?} {:?} queued for player {} but initial send failed",
            kind,
            sequence,
            recipient.value()
        );
    }

    reliable_host_lifecycle.queue_sent_event(
        recipient,
        sequence,
        kind,
        message,
        now_seconds,
    );
}

pub(super) fn send_host_message_to_network_player(
    transport: &UdpHostTransport,
    udp_host_clients: &[UdpHostClientRecord],
    recipient: NetworkPlayerId,
    message: &HostToClientMessage,
) -> bool {
    let Some(client) = udp_host_clients
        .iter()
        .find(|client| client.player_id == recipient)
    else {
        return false;
    };

    match transport.send_to_client(client.addr, message) {
        Ok(()) => true,
        Err(error) => {
            println!(
                "[UDP HOST] Failed to send message to player {} at {}: {:?}",
                recipient.value(),
                client.addr,
                error
            );
            false
        }
    }
}
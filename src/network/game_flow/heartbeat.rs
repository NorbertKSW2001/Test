use crate::network::dto::HeartbeatMessage;
use crate::network::game_flow::GameNetwork;
use crate::network::messages::{
    ClientToHostMessage,
    HostToClientMessage,
};
use crate::network::runtime::{
    ClientConnectionState,
    NetworkRuntime,
};

impl GameNetwork {
    pub(super) fn pump_heartbeats(
        &mut self,
        network_runtime: &mut NetworkRuntime,
        now_seconds: f32,
    ) {
        if !self.heartbeat_tracker.should_send(now_seconds) {
            return;
        }

        match network_runtime {
            NetworkRuntime::Host(host_runtime) => {
                let Some(transport) = self.udp_host_transport.as_ref() else {
                    return;
                };

                let sequence = host_runtime.next_sequence();

                let message = HostToClientMessage::Heartbeat(HeartbeatMessage {
                    sequence,
                    sender_time_seconds: now_seconds,
                });

                for client in &self.udp_host_clients {
                    if let Err(error) = transport.send_to_client(client.addr, &message) {
                        println!(
                            "[UDP HOST] Failed to send heartbeat to player {}: {:?}",
                            client.player_id.value(),
                            error
                        );
                    }
                }
            }
            NetworkRuntime::Client(client_runtime) => {
                let Some(transport) = self.udp_client_transport.as_ref() else {
                    return;
                };

                if client_runtime.connection_state != ClientConnectionState::Connected {
                    return;
                }

                let sequence = client_runtime.next_sequence();

                let message = ClientToHostMessage::Heartbeat(HeartbeatMessage {
                    sequence,
                    sender_time_seconds: now_seconds,
                });

                if let Err(error) = transport.send_to_host(&message) {
                    println!("[UDP CLIENT] Failed to send heartbeat: {:?}", error);
                }
            }
            NetworkRuntime::Offline(_) => {}
        }
    }
}
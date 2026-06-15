use std::collections::VecDeque;

use crate::network::dto::{
    JoinAcceptedMessage,
    JoinRequestMessage,
};
use crate::network::ids::NetworkPlayerId;
use crate::network::messages::{ClientToHostMessage, HostToClientMessage};
use crate::network::runtime::{
    ClientConnectionState,
    ClientNetworkRuntime,
    HostNetworkRuntime,
    NETWORK_PROTOCOL_VERSION,
};
use crate::network::transport::{
    ClientToHostPacket,
    HostRecipient,
    HostToClientPacket,
    NetworkChannel,
    NetworkTransport,
    TransportError,
    TransportResult,
};

#[derive(Debug, Default)]
pub struct FakeNetworkTransport {
    client_to_host: VecDeque<ClientToHostPacket>,
    host_to_client: VecDeque<HostToClientPacket>,
    pub sent_client_to_host_count: usize,
    pub sent_host_to_client_count: usize,
}

impl FakeNetworkTransport {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.client_to_host.clear();
        self.host_to_client.clear();
        self.sent_client_to_host_count = 0;
        self.sent_host_to_client_count = 0;
    }
}

impl NetworkTransport for FakeNetworkTransport {
    fn send_client_to_host(
        &mut self,
        packet: ClientToHostPacket,
    ) -> TransportResult<()> {
        self.sent_client_to_host_count += 1;
        self.client_to_host.push_back(packet);
        Ok(())
    }

    fn send_host_to_client(
        &mut self,
        packet: HostToClientPacket,
    ) -> TransportResult<()> {
        self.sent_host_to_client_count += 1;
        self.host_to_client.push_back(packet);
        Ok(())
    }

    fn drain_client_to_host(&mut self) -> Vec<ClientToHostPacket> {
        self.client_to_host.drain(..).collect()
    }

    fn drain_host_to_client(&mut self) -> Vec<HostToClientPacket> {
        self.host_to_client.drain(..).collect()
    }

    fn pending_client_to_host_count(&self) -> usize {
        self.client_to_host.len()
    }

    fn pending_host_to_client_count(&self) -> usize {
        self.host_to_client.len()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FakeJoinExchangeResult {
    pub assigned_player_id: NetworkPlayerId,
    pub requested_name: String,
    pub host_player_count_after_join: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FakeJoinError {
    Transport(TransportError),
    NoJoinRequestProduced,
    NoJoinResponseProduced,
    UnexpectedClientToHostMessage,
    UnexpectedHostToClientMessage,
    JoinRejected {
        reason: String,
    },
}

impl From<TransportError> for FakeJoinError {
    fn from(value: TransportError) -> Self {
        Self::Transport(value)
    }
}

pub fn run_fake_join_handshake(
    host_runtime: &mut HostNetworkRuntime,
    client_runtime: &mut ClientNetworkRuntime,
    requested_name: impl Into<String>,
) -> Result<FakeJoinExchangeResult, FakeJoinError> {
    let requested_name = requested_name.into();

    let mut transport = FakeNetworkTransport::new();

    client_runtime.connection_state = ClientConnectionState::ResolvingRoomCode;

    transport.send_client_to_host(ClientToHostPacket {
        from_player_id: client_runtime.local_player_id,
        channel: NetworkChannel::ReliableOrdered,
        message: ClientToHostMessage::JoinRequest(JoinRequestMessage {
            requested_name: requested_name.clone(),
            client_protocol_version: NETWORK_PROTOCOL_VERSION,
        }),
    })?;

    let host_inbound = transport.drain_client_to_host();

    if host_inbound.is_empty() {
        return Err(FakeJoinError::NoJoinRequestProduced);
    }

    for packet in host_inbound {
        match packet.message {
            ClientToHostMessage::JoinRequest(request) => {
                match host_runtime.handle_join_request(&request) {
                    Ok(accepted) => {
                        let assigned_player_id = accepted.assigned_player_id;

                        transport.send_host_to_client(HostToClientPacket {
                            recipient: HostRecipient::PendingClient,
                            channel: NetworkChannel::ReliableOrdered,
                            message: HostToClientMessage::JoinAccepted(accepted),
                        })?;

                        let client_inbound = transport.drain_host_to_client();

                        if client_inbound.is_empty() {
                            return Err(FakeJoinError::NoJoinResponseProduced);
                        }

                        for response_packet in client_inbound {
                            match response_packet.message {
                                HostToClientMessage::JoinAccepted(join_accepted) => {
                                    client_runtime.apply_join_accepted(&join_accepted);

                                    return Ok(FakeJoinExchangeResult {
                                        assigned_player_id,
                                        requested_name,
                                        host_player_count_after_join: host_runtime
                                            .player_count(),
                                    });
                                }
                                HostToClientMessage::JoinRejected(join_rejected) => {
                                    client_runtime.apply_join_rejected();

                                    return Err(FakeJoinError::JoinRejected {
                                        reason: join_rejected.reason,
                                    });
                                }
                                _ => {
                                    return Err(
                                        FakeJoinError::UnexpectedHostToClientMessage,
                                    );
                                }
                            }
                        }
                    }
                    Err(rejected) => {
                        transport.send_host_to_client(HostToClientPacket {
                            recipient: HostRecipient::PendingClient,
                            channel: NetworkChannel::ReliableOrdered,
                            message: HostToClientMessage::JoinRejected(rejected),
                        })?;

                        let client_inbound = transport.drain_host_to_client();

                        if client_inbound.is_empty() {
                            return Err(FakeJoinError::NoJoinResponseProduced);
                        }

                        for response_packet in client_inbound {
                            match response_packet.message {
                                HostToClientMessage::JoinRejected(join_rejected) => {
                                    client_runtime.apply_join_rejected();

                                    return Err(FakeJoinError::JoinRejected {
                                        reason: join_rejected.reason,
                                    });
                                }
                                HostToClientMessage::JoinAccepted(join_accepted) => {
                                    client_runtime.apply_join_accepted(
                                        &join_accepted,
                                    );

                                    return Ok(FakeJoinExchangeResult {
                                        assigned_player_id: join_accepted
                                            .assigned_player_id,
                                        requested_name,
                                        host_player_count_after_join: host_runtime
                                            .player_count(),
                                    });
                                }
                                _ => {
                                    return Err(
                                        FakeJoinError::UnexpectedHostToClientMessage,
                                    );
                                }
                            }
                        }
                    }
                }
            }
            _ => {
                return Err(FakeJoinError::UnexpectedClientToHostMessage);
            }
        }
    }

    Err(FakeJoinError::NoJoinResponseProduced)
}

pub fn build_join_request_packet(
    client_runtime: &mut ClientNetworkRuntime,
    requested_name: impl Into<String>,
) -> ClientToHostPacket {
    client_runtime.connection_state = ClientConnectionState::ResolvingRoomCode;

    ClientToHostPacket {
        from_player_id: client_runtime.local_player_id,
        channel: NetworkChannel::ReliableOrdered,
        message: ClientToHostMessage::JoinRequest(JoinRequestMessage {
            requested_name: requested_name.into(),
            client_protocol_version: NETWORK_PROTOCOL_VERSION,
        }),
    }
}

pub fn build_join_accepted_packet(
    accepted: JoinAcceptedMessage,
) -> HostToClientPacket {
    HostToClientPacket {
        recipient: HostRecipient::PendingClient,
        channel: NetworkChannel::ReliableOrdered,
        message: HostToClientMessage::JoinAccepted(accepted),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::dto::RoomCode;
    use crate::network::runtime::NetworkRuntime;

    #[test]
    fn fake_transport_queues_and_drains_client_to_host_packets() {
        let mut transport = FakeNetworkTransport::new();

        transport
            .send_client_to_host(ClientToHostPacket {
                from_player_id: None,
                channel: NetworkChannel::ReliableOrdered,
                message: ClientToHostMessage::JoinRequest(JoinRequestMessage {
                    requested_name: "Client".to_string(),
                    client_protocol_version: NETWORK_PROTOCOL_VERSION,
                }),
            })
            .expect("fake send should succeed");

        assert_eq!(transport.pending_client_to_host_count(), 1);
        assert!(transport.has_pending_packets());

        let drained = transport.drain_client_to_host();

        assert_eq!(drained.len(), 1);
        assert_eq!(transport.pending_client_to_host_count(), 0);
    }

    #[test]
    fn fake_join_handshake_accepts_client() {
        let mut host_runtime = match NetworkRuntime::new_host("Host") {
            NetworkRuntime::Host(runtime) => runtime,
            _ => panic!("expected host runtime"),
        };

        host_runtime.set_room_code(RoomCode::new("LOCAL1"));

        let mut client_runtime =
            match NetworkRuntime::new_client(RoomCode::new("LOCAL1")) {
                NetworkRuntime::Client(runtime) => runtime,
                _ => panic!("expected client runtime"),
            };

        let result = run_fake_join_handshake(
            &mut host_runtime,
            &mut client_runtime,
            "Client A",
        )
        .expect("fake join should succeed");

        assert_eq!(result.assigned_player_id, NetworkPlayerId::new(2));
        assert_eq!(result.host_player_count_after_join, 2);
        assert_eq!(client_runtime.local_player_id, Some(NetworkPlayerId::new(2)));
        assert_eq!(
            client_runtime.connection_state,
            ClientConnectionState::Connected
        );
    }

    #[test]
    fn fake_join_handshake_rejects_empty_name() {
        let mut host_runtime = match NetworkRuntime::new_host("Host") {
            NetworkRuntime::Host(runtime) => runtime,
            _ => panic!("expected host runtime"),
        };

        let mut client_runtime =
            match NetworkRuntime::new_client(RoomCode::new("LOCAL1")) {
                NetworkRuntime::Client(runtime) => runtime,
                _ => panic!("expected client runtime"),
            };

        let error = run_fake_join_handshake(
            &mut host_runtime,
            &mut client_runtime,
            "   ",
        )
        .expect_err("empty name should reject");

        assert_eq!(
            error,
            FakeJoinError::JoinRejected {
                reason: "Player name cannot be empty".to_string(),
            }
        );

        assert_eq!(
            client_runtime.connection_state,
            ClientConnectionState::ConnectionFailed
        );
    }
}
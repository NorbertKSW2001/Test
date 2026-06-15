use crate::network::dto::{
    JoinAcceptedMessage,
    JoinRejectedMessage,
    JoinRequestMessage,
    NetworkAuthorityMode,
    RoomCode,
};
use crate::network::ids::{
    NetworkMessageSequence,
    NetworkPlayerId,
    NetworkTick,
};

pub const NETWORK_PROTOCOL_VERSION: u32 = 1;

#[derive(Debug, Clone)]
pub enum NetworkRuntime {
    Offline(OfflineNetworkRuntime),
    Host(HostNetworkRuntime),
    Client(ClientNetworkRuntime),
}

#[derive(Debug, Clone)]
pub struct OfflineNetworkRuntime {
    pub local_player_id: NetworkPlayerId,
}

#[derive(Debug, Clone)]
pub struct HostNetworkRuntime {
    pub local_host_player_id: NetworkPlayerId,
    pub room_code: Option<RoomCode>,
    pub connected_players: Vec<NetworkPlayerRecord>,
    pub tick: NetworkTick,
    pub next_outgoing_sequence: NetworkMessageSequence,
    pub next_player_id_value: u64,
}

#[derive(Debug, Clone)]
pub struct ClientNetworkRuntime {
    pub local_player_id: Option<NetworkPlayerId>,
    pub room_code: Option<RoomCode>,
    pub connection_state: ClientConnectionState,
    pub last_received_tick: NetworkTick,
    pub next_outgoing_sequence: NetworkMessageSequence,
    pub last_rejection_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkPlayerRecord {
    pub player_id: NetworkPlayerId,
    pub display_name: String,
    pub is_host: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientConnectionState {
    Disconnected,
    ResolvingRoomCode,
    PunchingThrough,
    WaitingForJoinAccepted,
    Connected,
    ConnectionFailed,
}

impl NetworkRuntime {
    pub fn offline() -> Self {
        Self::Offline(OfflineNetworkRuntime {
            local_player_id: NetworkPlayerId::HOST,
        })
    }

    pub fn new_host(display_name: impl Into<String>) -> Self {
        let host_id = NetworkPlayerId::HOST;

        Self::Host(HostNetworkRuntime {
            local_host_player_id: host_id,
            room_code: None,
            connected_players: vec![NetworkPlayerRecord {
                player_id: host_id,
                display_name: display_name.into(),
                is_host: true,
            }],
            tick: NetworkTick::ZERO,
            next_outgoing_sequence: NetworkMessageSequence::new(1),
            next_player_id_value: 2,
        })
    }

    pub fn new_client(room_code: RoomCode) -> Self {
        Self::Client(ClientNetworkRuntime {
            local_player_id: None,
            room_code: Some(room_code),
            connection_state: ClientConnectionState::Disconnected,
            last_received_tick: NetworkTick::ZERO,
            next_outgoing_sequence: NetworkMessageSequence::new(1),
            last_rejection_reason: None,
        })
    }

    pub fn authority_mode(&self) -> NetworkAuthorityMode {
        match self {
            Self::Offline(_) => NetworkAuthorityMode::Offline,
            Self::Host(_) => NetworkAuthorityMode::Host,
            Self::Client(_) => NetworkAuthorityMode::Client,
        }
    }

    pub fn is_offline(&self) -> bool {
        matches!(self, Self::Offline(_))
    }

    pub fn is_host(&self) -> bool {
        matches!(self, Self::Host(_))
    }

    pub fn is_client(&self) -> bool {
        matches!(self, Self::Client(_))
    }

    pub fn is_authoritative_simulation(&self) -> bool {
        matches!(self, Self::Offline(_) | Self::Host(_))
    }

    pub fn local_network_player_id(&self) -> Option<NetworkPlayerId> {
        match self {
            Self::Offline(runtime) => Some(runtime.local_player_id),
            Self::Host(runtime) => Some(runtime.local_host_player_id),
            Self::Client(runtime) => runtime.local_player_id,
        }
    }
}

impl HostNetworkRuntime {
    pub fn set_room_code(&mut self, room_code: RoomCode) {
        self.room_code = Some(room_code);
    }

    pub fn clear_room_code(&mut self) {
        self.room_code = None;
    }

    pub fn advance_tick(&mut self) -> NetworkTick {
        self.tick = self.tick.next();
        self.tick
    }

    pub fn next_sequence(&mut self) -> NetworkMessageSequence {
        let current = self.next_outgoing_sequence;
        self.next_outgoing_sequence = self.next_outgoing_sequence.next();
        current
    }

    pub fn player_count(&self) -> usize {
        self.connected_players.len()
    }

    pub fn has_player(&self, player_id: NetworkPlayerId) -> bool {
        self.connected_players
            .iter()
            .any(|player| player.player_id == player_id)
    }

    pub fn connected_player(
        &self,
        player_id: NetworkPlayerId,
    ) -> Option<&NetworkPlayerRecord> {
        self.connected_players
            .iter()
            .find(|player| player.player_id == player_id)
    }

    pub fn handle_join_request(
        &mut self,
        request: &JoinRequestMessage,
    ) -> Result<JoinAcceptedMessage, JoinRejectedMessage> {
        if request.client_protocol_version != NETWORK_PROTOCOL_VERSION {
            return Err(JoinRejectedMessage {
                reason: format!(
                    "Protocol mismatch: client={}, host={}",
                    request.client_protocol_version,
                    NETWORK_PROTOCOL_VERSION
                ),
            });
        }

        let requested_name = request.requested_name.trim();

        if requested_name.is_empty() {
            return Err(JoinRejectedMessage {
                reason: "Player name cannot be empty".to_string(),
            });
        }

        let assigned_player_id = self.allocate_player_id();

        self.connected_players.push(NetworkPlayerRecord {
            player_id: assigned_player_id,
            display_name: requested_name.to_string(),
            is_host: false,
        });

        Ok(JoinAcceptedMessage {
            assigned_player_id,
            room_code: self.room_code.clone(),
            server_protocol_version: NETWORK_PROTOCOL_VERSION,
        })
    }

    fn allocate_player_id(&mut self) -> NetworkPlayerId {
        let player_id = NetworkPlayerId::new(self.next_player_id_value);
        self.next_player_id_value = self.next_player_id_value.wrapping_add(1);
        player_id
    }
}

impl ClientNetworkRuntime {
    pub fn next_sequence(&mut self) -> NetworkMessageSequence {
        let current = self.next_outgoing_sequence;
        self.next_outgoing_sequence = self.next_outgoing_sequence.next();
        current
    }

    pub fn mark_connected(&mut self, assigned_player_id: NetworkPlayerId) {
        self.local_player_id = Some(assigned_player_id);
        self.connection_state = ClientConnectionState::Connected;
        self.last_rejection_reason = None;
    }

    pub fn mark_failed(&mut self) {
        self.connection_state = ClientConnectionState::ConnectionFailed;
    }

    pub fn apply_join_accepted(&mut self, message: &JoinAcceptedMessage) {
        self.local_player_id = Some(message.assigned_player_id);
        self.connection_state = ClientConnectionState::Connected;
        self.last_rejection_reason = None;

        if self.room_code.is_none() {
            self.room_code = message.room_code.clone();
        }
    }

    pub fn apply_join_rejected(&mut self) {
        self.local_player_id = None;
        self.connection_state = ClientConnectionState::ConnectionFailed;
    }

    pub fn apply_join_rejected_with_reason(
        &mut self,
        message: &JoinRejectedMessage,
    ) {
        self.local_player_id = None;
        self.connection_state = ClientConnectionState::ConnectionFailed;
        self.last_rejection_reason = Some(message.reason.clone());
    }
}
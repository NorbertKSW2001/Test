use std::net::SocketAddr;

use serde::{Deserialize, Serialize};

pub const RENDEZVOUS_MAX_ROOM_CODE_LEN: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum GameToRendezvousMessage {
    RegisterHost {
        protocol_version: u32,
        room_code: String,
        host_nonce: u64,
    },
    HostKeepAlive {
        room_code: String,
        host_nonce: u64,
    },
    ResolveRoom {
        protocol_version: u32,
        room_code: String,
        client_nonce: u64,
    },
    ClientKeepAlive {
        room_code: String,
        client_nonce: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RendezvousToGameMessage {
    HostRegistered {
        room_code: String,
        observed_addr: SocketAddr,
    },
    RoomResolved {
        room_code: String,
        host_addr: SocketAddr,
        client_observed_addr: SocketAddr,
    },
    ClientCandidateForHost {
        room_code: String,
        client_addr: SocketAddr,
        client_nonce: u64,
    },
    Rejected {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PeerPunchMessage {
    Punch {
        room_code: String,
        nonce: u64,
    },
    PunchAck {
        room_code: String,
        nonce: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RendezvousClientWireMessage {
    pub message: GameToRendezvousMessage,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RendezvousServerWireMessage {
    pub message: RendezvousToGameMessage,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerPunchWireMessage {
    pub message: PeerPunchMessage,
}

#[derive(Debug)]
pub enum RendezvousProtocolError {
    Serialize(serde_json::Error),
    Deserialize(serde_json::Error),
}

impl RendezvousClientWireMessage {
    pub fn new(message: GameToRendezvousMessage) -> Self {
        Self { message }
    }

    pub fn to_json_bytes(&self) -> Result<Vec<u8>, RendezvousProtocolError> {
        serde_json::to_vec(self).map_err(RendezvousProtocolError::Serialize)
    }

    pub fn from_json_slice(bytes: &[u8]) -> Result<Self, RendezvousProtocolError> {
        serde_json::from_slice(bytes).map_err(RendezvousProtocolError::Deserialize)
    }
}

impl RendezvousServerWireMessage {
    pub fn new(message: RendezvousToGameMessage) -> Self {
        Self { message }
    }

    pub fn to_json_bytes(&self) -> Result<Vec<u8>, RendezvousProtocolError> {
        serde_json::to_vec(self).map_err(RendezvousProtocolError::Serialize)
    }

    pub fn from_json_slice(bytes: &[u8]) -> Result<Self, RendezvousProtocolError> {
        serde_json::from_slice(bytes).map_err(RendezvousProtocolError::Deserialize)
    }
}

impl PeerPunchWireMessage {
    pub fn new(message: PeerPunchMessage) -> Self {
        Self { message }
    }

    pub fn to_json_bytes(&self) -> Result<Vec<u8>, RendezvousProtocolError> {
        serde_json::to_vec(self).map_err(RendezvousProtocolError::Serialize)
    }

    pub fn from_json_slice(bytes: &[u8]) -> Result<Self, RendezvousProtocolError> {
        serde_json::from_slice(bytes).map_err(RendezvousProtocolError::Deserialize)
    }
}

pub fn normalize_room_code(room_code: &str) -> String {
    room_code.trim().to_ascii_uppercase()
}

pub fn is_valid_room_code(room_code: &str) -> bool {
    let normalized = normalize_room_code(room_code);

    !normalized.is_empty()
        && normalized.len() <= RENDEZVOUS_MAX_ROOM_CODE_LEN
        && normalized.chars().all(|character| character.is_ascii_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(port: u16) -> SocketAddr {
        format!("127.0.0.1:{port}")
            .parse()
            .expect("test socket addr should parse")
    }

    #[test]
    fn room_code_normalization_trims_and_uppercases() {
        assert_eq!(normalize_room_code(" abc123 "), "ABC123");
    }

    #[test]
    fn room_code_validation_accepts_ascii_alphanumeric_up_to_12_chars() {
        assert!(is_valid_room_code("ABC123"));
        assert!(is_valid_room_code("abc123"));
        assert!(is_valid_room_code("A1B2C3D4E5F6"));
    }

    #[test]
    fn room_code_validation_rejects_empty_too_long_or_non_alphanumeric() {
        assert!(!is_valid_room_code(""));
        assert!(!is_valid_room_code("   "));
        assert!(!is_valid_room_code("ABCDEFGHIJKLM"));
        assert!(!is_valid_room_code("ABC-123"));
        assert!(!is_valid_room_code("ABC 123"));
    }

    #[test]
    fn client_wire_message_round_trips_through_json() {
        let wire = RendezvousClientWireMessage::new(GameToRendezvousMessage::RegisterHost {
            protocol_version: 1,
            room_code: "ABC123".to_string(),
            host_nonce: 42,
        });

        let bytes = wire
            .to_json_bytes()
            .expect("client wire message should serialize");
        let parsed = RendezvousClientWireMessage::from_json_slice(&bytes)
            .expect("client wire message should deserialize");

        assert_eq!(parsed, wire);
    }

    #[test]
    fn server_wire_message_round_trips_through_json() {
        let wire = RendezvousServerWireMessage::new(
            RendezvousToGameMessage::RoomResolved {
                room_code: "ABC123".to_string(),
                host_addr: addr(40000),
                client_observed_addr: addr(50000),
            },
        );

        let bytes = wire
            .to_json_bytes()
            .expect("server wire message should serialize");
        let parsed = RendezvousServerWireMessage::from_json_slice(&bytes)
            .expect("server wire message should deserialize");

        assert_eq!(parsed, wire);
    }

    #[test]
    fn peer_punch_wire_message_round_trips_through_json() {
        let wire = PeerPunchWireMessage::new(PeerPunchMessage::Punch {
            room_code: "ABC123".to_string(),
            nonce: 99,
        });

        let bytes = wire
            .to_json_bytes()
            .expect("peer punch wire message should serialize");
        let parsed = PeerPunchWireMessage::from_json_slice(&bytes)
            .expect("peer punch wire message should deserialize");

        assert_eq!(parsed, wire);
    }
}
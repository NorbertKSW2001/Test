use std::collections::HashMap;
use std::net::SocketAddr;

use crate::network::rendezvous::protocol::{
    is_valid_room_code,
    normalize_room_code,
    GameToRendezvousMessage,
    RendezvousToGameMessage,
};
use crate::network::runtime::NETWORK_PROTOCOL_VERSION;

pub const DEFAULT_ROOM_TTL_SECONDS: f32 = 30.0;

#[derive(Debug, Clone, PartialEq)]
pub struct RendezvousServerConfig {
    pub room_ttl_seconds: f32,
}

impl Default for RendezvousServerConfig {
    fn default() -> Self {
        Self {
            room_ttl_seconds: DEFAULT_ROOM_TTL_SECONDS,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RendezvousRoom {
    pub room_code: String,
    pub host_addr: SocketAddr,
    pub host_nonce: u64,
    pub registered_seconds: f32,
    pub last_host_keepalive_seconds: f32,
    pub last_client_addr: Option<SocketAddr>,
    pub last_client_nonce: Option<u64>,
    pub last_client_seen_seconds: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RendezvousServerAction {
    pub recipient_addr: SocketAddr,
    pub message: RendezvousToGameMessage,
}

#[derive(Debug, Clone)]
pub struct RendezvousServerState {
    config: RendezvousServerConfig,
    rooms: HashMap<String, RendezvousRoom>,
}

impl Default for RendezvousServerState {
    fn default() -> Self {
        Self::new(RendezvousServerConfig::default())
    }
}

impl RendezvousServerState {
    pub fn new(config: RendezvousServerConfig) -> Self {
        Self {
            config,
            rooms: HashMap::new(),
        }
    }

    pub fn handle_message(
        &mut self,
        from_addr: SocketAddr,
        message: GameToRendezvousMessage,
        now_seconds: f32,
    ) -> Vec<RendezvousServerAction> {
        self.expire_stale_rooms(now_seconds);

        match message {
            GameToRendezvousMessage::RegisterHost {
                protocol_version,
                room_code,
                host_nonce,
            } => self.handle_register_host(
                from_addr,
                protocol_version,
                room_code,
                host_nonce,
                now_seconds,
            ),
            GameToRendezvousMessage::HostKeepAlive {
                room_code,
                host_nonce,
            } => self.handle_host_keepalive(
                from_addr,
                room_code,
                host_nonce,
                now_seconds,
            ),
            GameToRendezvousMessage::ResolveRoom {
                protocol_version,
                room_code,
                client_nonce,
            } => self.handle_resolve_room(
                from_addr,
                protocol_version,
                room_code,
                client_nonce,
                now_seconds,
            ),
            GameToRendezvousMessage::ClientKeepAlive {
                room_code,
                client_nonce,
            } => self.handle_client_keepalive(
                from_addr,
                room_code,
                client_nonce,
                now_seconds,
            ),
        }
    }

    pub fn expire_stale_rooms(&mut self, now_seconds: f32) -> usize {
        let before = self.rooms.len();
        let ttl = self.config.room_ttl_seconds;

        self.rooms.retain(|room_code, room| {
            let age = now_seconds - room.last_host_keepalive_seconds;
            let keep = age <= ttl;

            if !keep {
                println!(
                    "[RENDEZVOUS SERVER] Expired stale room={} host_addr={} age_seconds={:.2}",
                    room_code,
                    room.host_addr,
                    age
                );
            }

            keep
        });

        before - self.rooms.len()
    }

    pub fn room_count(&self) -> usize {
        self.rooms.len()
    }

    pub fn room(&self, room_code: &str) -> Option<&RendezvousRoom> {
        let normalized = normalize_room_code(room_code);
        self.rooms.get(&normalized)
    }

    fn handle_register_host(
        &mut self,
        from_addr: SocketAddr,
        protocol_version: u32,
        room_code: String,
        host_nonce: u64,
        now_seconds: f32,
    ) -> Vec<RendezvousServerAction> {
        if protocol_version != NETWORK_PROTOCOL_VERSION {
            return vec![reject(
                from_addr,
                format!(
                    "Protocol mismatch: game={}, rendezvous={}",
                    protocol_version, NETWORK_PROTOCOL_VERSION
                ),
            )];
        }

        if !is_valid_room_code(&room_code) {
            return vec![reject(
                from_addr,
                "Invalid room code. Use 1-12 ASCII alphanumeric characters.".to_string(),
            )];
        }

        let room_code = normalize_room_code(&room_code);

        if let Some(existing_room) = self.rooms.get_mut(&room_code) {
            if existing_room.host_nonce == host_nonce {
                if existing_room.host_addr != from_addr {
                    println!(
                        "[RENDEZVOUS SERVER] Host re-register endpoint update room={} old_addr={} new_addr={}",
                        room_code,
                        existing_room.host_addr,
                        from_addr
                    );
                    existing_room.host_addr = from_addr;
                }

                existing_room.last_host_keepalive_seconds = now_seconds;

                println!(
                    "[RENDEZVOUS SERVER] Host re-register accepted room={} addr={} nonce={}",
                    room_code,
                    from_addr,
                    host_nonce
                );

                return vec![RendezvousServerAction {
                    recipient_addr: from_addr,
                    message: RendezvousToGameMessage::HostRegistered {
                        room_code,
                        observed_addr: from_addr,
                    },
                }];
            }

            return vec![reject(
                from_addr,
                format!("Room code {} is already registered", room_code),
            )];
        }

        let room = RendezvousRoom {
            room_code: room_code.clone(),
            host_addr: from_addr,
            host_nonce,
            registered_seconds: now_seconds,
            last_host_keepalive_seconds: now_seconds,
            last_client_addr: None,
            last_client_nonce: None,
            last_client_seen_seconds: None,
        };

        self.rooms.insert(room_code.clone(), room);

        println!(
            "[RENDEZVOUS SERVER] Registered host room={} addr={} nonce={}",
            room_code,
            from_addr,
            host_nonce
        );

        vec![RendezvousServerAction {
            recipient_addr: from_addr,
            message: RendezvousToGameMessage::HostRegistered {
                room_code,
                observed_addr: from_addr,
            },
        }]
    }

    fn handle_host_keepalive(
        &mut self,
        from_addr: SocketAddr,
        room_code: String,
        host_nonce: u64,
        now_seconds: f32,
    ) -> Vec<RendezvousServerAction> {
        let room_code = normalize_room_code(&room_code);

        let Some(room) = self.rooms.get_mut(&room_code) else {
            return vec![reject(
                from_addr,
                format!("Room code {} is not registered", room_code),
            )];
        };

        if room.host_nonce != host_nonce {
            return vec![reject(
                from_addr,
                format!("Host nonce mismatch for room {}", room_code),
            )];
        }

        if room.host_addr != from_addr {
            println!(
                "[RENDEZVOUS SERVER] Host endpoint updated room={} old_addr={} new_addr={}",
                room_code,
                room.host_addr,
                from_addr
            );
            room.host_addr = from_addr;
        }

        room.last_host_keepalive_seconds = now_seconds;

        vec![RendezvousServerAction {
            recipient_addr: from_addr,
            message: RendezvousToGameMessage::HostRegistered {
                room_code,
                observed_addr: from_addr,
            },
        }]
    }

    fn handle_resolve_room(
        &mut self,
        from_addr: SocketAddr,
        protocol_version: u32,
        room_code: String,
        client_nonce: u64,
        now_seconds: f32,
    ) -> Vec<RendezvousServerAction> {
        if protocol_version != NETWORK_PROTOCOL_VERSION {
            return vec![reject(
                from_addr,
                format!(
                    "Protocol mismatch: game={}, rendezvous={}",
                    protocol_version, NETWORK_PROTOCOL_VERSION
                ),
            )];
        }

        let room_code = normalize_room_code(&room_code);

        let Some(room) = self.rooms.get_mut(&room_code) else {
            return vec![reject(
                from_addr,
                format!("Room code {} was not found", room_code),
            )];
        };

        room.last_client_addr = Some(from_addr);
        room.last_client_nonce = Some(client_nonce);
        room.last_client_seen_seconds = Some(now_seconds);

        println!(
            "[RENDEZVOUS SERVER] Resolved room={} client={} host={} client_nonce={}",
            room_code,
            from_addr,
            room.host_addr,
            client_nonce
        );

        vec![
            RendezvousServerAction {
                recipient_addr: from_addr,
                message: RendezvousToGameMessage::RoomResolved {
                    room_code: room_code.clone(),
                    host_addr: room.host_addr,
                    client_observed_addr: from_addr,
                },
            },
            RendezvousServerAction {
                recipient_addr: room.host_addr,
                message: RendezvousToGameMessage::ClientCandidateForHost {
                    room_code,
                    client_addr: from_addr,
                    client_nonce,
                },
            },
        ]
    }

    fn handle_client_keepalive(
        &mut self,
        from_addr: SocketAddr,
        room_code: String,
        client_nonce: u64,
        now_seconds: f32,
    ) -> Vec<RendezvousServerAction> {
        let room_code = normalize_room_code(&room_code);

        let Some(room) = self.rooms.get_mut(&room_code) else {
            return vec![reject(
                from_addr,
                format!("Room code {} was not found", room_code),
            )];
        };

        if room.last_client_nonce != Some(client_nonce) {
            return vec![reject(
                from_addr,
                format!("Client nonce mismatch for room {}", room_code),
            )];
        }

        room.last_client_addr = Some(from_addr);
        room.last_client_seen_seconds = Some(now_seconds);

        vec![RendezvousServerAction {
            recipient_addr: room.host_addr,
            message: RendezvousToGameMessage::ClientCandidateForHost {
                room_code,
                client_addr: from_addr,
                client_nonce,
            },
        }]
    }
}

fn reject(recipient_addr: SocketAddr, reason: String) -> RendezvousServerAction {
    RendezvousServerAction {
        recipient_addr,
        message: RendezvousToGameMessage::Rejected { reason },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(port: u16) -> SocketAddr {
        format!("127.0.0.1:{port}")
            .parse()
            .expect("test socket addr should parse")
    }

    fn register_host(room_code: &str, host_nonce: u64) -> GameToRendezvousMessage {
        GameToRendezvousMessage::RegisterHost {
            protocol_version: NETWORK_PROTOCOL_VERSION,
            room_code: room_code.to_string(),
            host_nonce,
        }
    }

    fn resolve_room(room_code: &str, client_nonce: u64) -> GameToRendezvousMessage {
        GameToRendezvousMessage::ResolveRoom {
            protocol_version: NETWORK_PROTOCOL_VERSION,
            room_code: room_code.to_string(),
            client_nonce,
        }
    }

    #[test]
    fn register_host_creates_room_and_returns_observed_endpoint() {
        let mut state = RendezvousServerState::default();
        let host_addr = addr(41000);

        let actions = state.handle_message(host_addr, register_host("abc123", 77), 1.0);

        assert_eq!(state.room_count(), 1);
        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0].recipient_addr, host_addr);
        assert_eq!(
            actions[0].message,
            RendezvousToGameMessage::HostRegistered {
                room_code: "ABC123".to_string(),
                observed_addr: host_addr,
            }
        );

        let room = state.room("ABC123").expect("room should exist");
        assert_eq!(room.host_addr, host_addr);
        assert_eq!(room.host_nonce, 77);
    }

    #[test]
    fn duplicate_active_room_is_rejected() {
        let mut state = RendezvousServerState::default();

        state.handle_message(addr(41000), register_host("ABC123", 77), 1.0);
        let actions = state.handle_message(addr(41001), register_host("ABC123", 88), 2.0);

        assert_eq!(state.room_count(), 1);
        assert_eq!(actions.len(), 1);

        match &actions[0].message {
            RendezvousToGameMessage::Rejected { reason } => {
                assert!(reason.contains("already registered"));
            }
            other => panic!("expected Rejected, got {:?}", other),
        }
    }

    #[test]
    fn stale_room_expires_and_can_be_registered_again() {
        let mut state = RendezvousServerState::new(RendezvousServerConfig {
            room_ttl_seconds: 5.0,
        });

        state.handle_message(addr(41000), register_host("ABC123", 77), 1.0);

        let expired = state.expire_stale_rooms(7.1);
        assert_eq!(expired, 1);
        assert_eq!(state.room_count(), 0);

        let actions = state.handle_message(addr(41001), register_host("ABC123", 88), 7.2);

        assert_eq!(state.room_count(), 1);
        assert_eq!(
            actions[0].message,
            RendezvousToGameMessage::HostRegistered {
                room_code: "ABC123".to_string(),
                observed_addr: addr(41001),
            }
        );
    }

    #[test]
    fn host_keepalive_refreshes_room_ttl() {
        let mut state = RendezvousServerState::new(RendezvousServerConfig {
            room_ttl_seconds: 5.0,
        });

        state.handle_message(addr(41000), register_host("ABC123", 77), 1.0);

        state.handle_message(
            addr(41000),
            GameToRendezvousMessage::HostKeepAlive {
                room_code: "ABC123".to_string(),
                host_nonce: 77,
            },
            4.0,
        );

        let expired = state.expire_stale_rooms(8.5);
        assert_eq!(expired, 0);
        assert_eq!(state.room_count(), 1);

        let room = state.room("ABC123").expect("room should still exist");
        assert_eq!(room.last_host_keepalive_seconds, 4.0);
    }

    #[test]
    fn host_keepalive_with_wrong_nonce_is_rejected() {
        let mut state = RendezvousServerState::default();

        state.handle_message(addr(41000), register_host("ABC123", 77), 1.0);

        let actions = state.handle_message(
            addr(41000),
            GameToRendezvousMessage::HostKeepAlive {
                room_code: "ABC123".to_string(),
                host_nonce: 88,
            },
            2.0,
        );

        assert_eq!(actions.len(), 1);

        match &actions[0].message {
            RendezvousToGameMessage::Rejected { reason } => {
                assert!(reason.contains("Host nonce mismatch"));
            }
            other => panic!("expected Rejected, got {:?}", other),
        }
    }

    #[test]
    fn resolve_missing_room_is_rejected() {
        let mut state = RendezvousServerState::default();

        let actions = state.handle_message(addr(51000), resolve_room("ABC123", 123), 1.0);

        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0].recipient_addr, addr(51000));

        match &actions[0].message {
            RendezvousToGameMessage::Rejected { reason } => {
                assert!(reason.contains("was not found"));
            }
            other => panic!("expected Rejected, got {:?}", other),
        }
    }

    #[test]
    fn resolve_active_room_returns_host_to_client_and_client_candidate_to_host() {
        let mut state = RendezvousServerState::default();
        let host_addr = addr(41000);
        let client_addr = addr(51000);

        state.handle_message(host_addr, register_host("ABC123", 77), 1.0);

        let actions = state.handle_message(client_addr, resolve_room("ABC123", 123), 2.0);

        assert_eq!(actions.len(), 2);

        assert_eq!(actions[0].recipient_addr, client_addr);
        assert_eq!(
            actions[0].message,
            RendezvousToGameMessage::RoomResolved {
                room_code: "ABC123".to_string(),
                host_addr,
                client_observed_addr: client_addr,
            }
        );

        assert_eq!(actions[1].recipient_addr, host_addr);
        assert_eq!(
            actions[1].message,
            RendezvousToGameMessage::ClientCandidateForHost {
                room_code: "ABC123".to_string(),
                client_addr,
                client_nonce: 123,
            }
        );

        let room = state.room("ABC123").expect("room should exist");
        assert_eq!(room.last_client_addr, Some(client_addr));
        assert_eq!(room.last_client_nonce, Some(123));
        assert_eq!(room.last_client_seen_seconds, Some(2.0));
    }

    #[test]
    fn client_keepalive_repeats_candidate_to_host() {
        let mut state = RendezvousServerState::default();
        let host_addr = addr(41000);
        let client_addr = addr(51000);

        state.handle_message(host_addr, register_host("ABC123", 77), 1.0);
        state.handle_message(client_addr, resolve_room("ABC123", 123), 2.0);

        let actions = state.handle_message(
            client_addr,
            GameToRendezvousMessage::ClientKeepAlive {
                room_code: "ABC123".to_string(),
                client_nonce: 123,
            },
            3.0,
        );

        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0].recipient_addr, host_addr);
        assert_eq!(
            actions[0].message,
            RendezvousToGameMessage::ClientCandidateForHost {
                room_code: "ABC123".to_string(),
                client_addr,
                client_nonce: 123,
            }
        );

        let room = state.room("ABC123").expect("room should exist");
        assert_eq!(room.last_client_seen_seconds, Some(3.0));
    }

    #[test]
    fn invalid_room_code_is_rejected() {
        let mut state = RendezvousServerState::default();
        let actions = state.handle_message(addr(41000), register_host("ABC-123", 77), 1.0);

        assert_eq!(actions.len(), 1);

        match &actions[0].message {
            RendezvousToGameMessage::Rejected { reason } => {
                assert!(reason.contains("Invalid room code"));
            }
            other => panic!("expected Rejected, got {:?}", other),
        }
    }

    #[test]
    fn protocol_mismatch_is_rejected() {
        let mut state = RendezvousServerState::default();

        let actions = state.handle_message(
            addr(41000),
            GameToRendezvousMessage::RegisterHost {
                protocol_version: NETWORK_PROTOCOL_VERSION + 1,
                room_code: "ABC123".to_string(),
                host_nonce: 77,
            },
            1.0,
        );

        assert_eq!(actions.len(), 1);

        match &actions[0].message {
            RendezvousToGameMessage::Rejected { reason } => {
                assert!(reason.contains("Protocol mismatch"));
            }
            other => panic!("expected Rejected, got {:?}", other),
        }
    }
}
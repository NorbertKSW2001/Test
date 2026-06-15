use std::collections::VecDeque;
use std::net::SocketAddr;

use crate::network::rendezvous::protocol::{
    is_valid_room_code,
    normalize_room_code,
    GameToRendezvousMessage,
    PeerPunchMessage,
    RendezvousToGameMessage,
};
use crate::network::runtime::NETWORK_PROTOCOL_VERSION;

pub const DEFAULT_RENDEZVOUS_RETRY_INTERVAL_SECONDS: f32 = 0.50;
pub const DEFAULT_RENDEZVOUS_KEEPALIVE_INTERVAL_SECONDS: f32 = 5.0;
pub const DEFAULT_PEER_PUNCH_INTERVAL_SECONDS: f32 = 0.10;
pub const DEFAULT_RENDEZVOUS_TIMEOUT_SECONDS: f32 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RendezvousClientRole {
    Host,
    Client,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RendezvousClientState {
    Idle,
    RegisteringHost,
    HostRegistered,
    ResolvingRoom,
    Punching,
    DirectReady,
    Failed(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct RendezvousClientConfig {
    pub server_addr: SocketAddr,
    pub retry_interval_seconds: f32,
    pub keepalive_interval_seconds: f32,
    pub peer_punch_interval_seconds: f32,
    pub timeout_seconds: f32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RendezvousClientOutboundPayload {
    ToRendezvous(GameToRendezvousMessage),
    PeerPunch(PeerPunchMessage),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RendezvousClientOutboundDatagram {
    pub target_addr: SocketAddr,
    pub payload: RendezvousClientOutboundPayload,
}

#[derive(Debug, Clone)]
pub struct RendezvousClient {
    config: RendezvousClientConfig,
    state: RendezvousClientState,
    role: Option<RendezvousClientRole>,
    room_code: Option<String>,
    host_nonce: Option<u64>,
    client_nonce: Option<u64>,
    observed_addr: Option<SocketAddr>,
    host_addr: Option<SocketAddr>,
    client_addr: Option<SocketAddr>,
    started_seconds: f32,
    last_rendezvous_send_seconds: f32,
    last_keepalive_seconds: f32,
    last_peer_punch_seconds: f32,
    outbound: VecDeque<RendezvousClientOutboundDatagram>,
}

impl RendezvousClientConfig {
    pub fn new(server_addr: SocketAddr) -> Self {
        Self {
            server_addr,
            retry_interval_seconds: DEFAULT_RENDEZVOUS_RETRY_INTERVAL_SECONDS,
            keepalive_interval_seconds: DEFAULT_RENDEZVOUS_KEEPALIVE_INTERVAL_SECONDS,
            peer_punch_interval_seconds: DEFAULT_PEER_PUNCH_INTERVAL_SECONDS,
            timeout_seconds: DEFAULT_RENDEZVOUS_TIMEOUT_SECONDS,
        }
    }
}

impl RendezvousClient {
    pub fn new(config: RendezvousClientConfig) -> Self {
        Self {
            config,
            state: RendezvousClientState::Idle,
            role: None,
            room_code: None,
            host_nonce: None,
            client_nonce: None,
            observed_addr: None,
            host_addr: None,
            client_addr: None,
            started_seconds: 0.0,
            last_rendezvous_send_seconds: -DEFAULT_RENDEZVOUS_RETRY_INTERVAL_SECONDS,
            last_keepalive_seconds: -DEFAULT_RENDEZVOUS_KEEPALIVE_INTERVAL_SECONDS,
            last_peer_punch_seconds: -DEFAULT_PEER_PUNCH_INTERVAL_SECONDS,
            outbound: VecDeque::new(),
        }
    }

    pub fn state(&self) -> &RendezvousClientState {
        &self.state
    }

    pub fn role(&self) -> Option<RendezvousClientRole> {
        self.role
    }

    pub fn room_code(&self) -> Option<&str> {
        self.room_code.as_deref()
    }

    pub fn observed_addr(&self) -> Option<SocketAddr> {
        self.observed_addr
    }

    pub fn host_addr(&self) -> Option<SocketAddr> {
        self.host_addr
    }

    pub fn client_addr(&self) -> Option<SocketAddr> {
        self.client_addr
    }

    pub fn has_pending_outbound(&self) -> bool {
        !self.outbound.is_empty()
    }

    pub fn drain_outbound(&mut self) -> Vec<RendezvousClientOutboundDatagram> {
        self.outbound.drain(..).collect()
    }

    pub fn start_host_registration(
        &mut self,
        room_code: &str,
        host_nonce: u64,
        now_seconds: f32,
    ) {
        let normalized_room_code = normalize_room_code(room_code);

        if !is_valid_room_code(&normalized_room_code) {
            self.fail(format!(
                "Invalid room code '{}'. Use 1-12 ASCII alphanumeric characters.",
                room_code
            ));
            return;
        }

        self.reset_session_tracking(now_seconds);
        self.role = Some(RendezvousClientRole::Host);
        self.room_code = Some(normalized_room_code.clone());
        self.host_nonce = Some(host_nonce);
        self.state = RendezvousClientState::RegisteringHost;

        self.queue_rendezvous_message(GameToRendezvousMessage::RegisterHost {
            protocol_version: NETWORK_PROTOCOL_VERSION,
            room_code: normalized_room_code.clone(),
            host_nonce,
        });

        self.last_rendezvous_send_seconds = now_seconds;

        println!(
            "[RENDEZVOUS CLIENT] Host register room={} server={} nonce={}",
            normalized_room_code,
            self.config.server_addr,
            host_nonce
        );
    }

    pub fn start_room_resolution(
        &mut self,
        room_code: &str,
        client_nonce: u64,
        now_seconds: f32,
    ) {
        let normalized_room_code = normalize_room_code(room_code);

        if !is_valid_room_code(&normalized_room_code) {
            self.fail(format!(
                "Invalid room code '{}'. Use 1-12 ASCII alphanumeric characters.",
                room_code
            ));
            return;
        }

        self.reset_session_tracking(now_seconds);
        self.role = Some(RendezvousClientRole::Client);
        self.room_code = Some(normalized_room_code.clone());
        self.client_nonce = Some(client_nonce);
        self.state = RendezvousClientState::ResolvingRoom;

        self.queue_rendezvous_message(GameToRendezvousMessage::ResolveRoom {
            protocol_version: NETWORK_PROTOCOL_VERSION,
            room_code: normalized_room_code.clone(),
            client_nonce,
        });

        self.last_rendezvous_send_seconds = now_seconds;

        println!(
            "[RENDEZVOUS CLIENT] Client resolve room={} server={} nonce={}",
            normalized_room_code,
            self.config.server_addr,
            client_nonce
        );
    }

    pub fn tick(&mut self, now_seconds: f32) {
        if self.is_terminal() {
            return;
        }

        if self.role.is_some()
            && now_seconds - self.started_seconds >= self.config.timeout_seconds
            && !matches!(
                self.state,
                RendezvousClientState::HostRegistered
                    | RendezvousClientState::DirectReady
                    | RendezvousClientState::Failed(_)
            )
        {
            self.fail("Rendezvous operation timed out".to_string());
            return;
        }

        match self.state {
            RendezvousClientState::Idle
            | RendezvousClientState::DirectReady
            | RendezvousClientState::Failed(_) => {}
            RendezvousClientState::RegisteringHost => {
                if self.rendezvous_retry_due(now_seconds) {
                    self.queue_host_register_retry(now_seconds);
                }
            }
            RendezvousClientState::HostRegistered => {
                if self.keepalive_due(now_seconds) {
                    self.queue_host_keepalive(now_seconds);
                }
            }
            RendezvousClientState::ResolvingRoom => {
                if self.rendezvous_retry_due(now_seconds) {
                    self.queue_client_resolve_retry(now_seconds);
                }
            }
            RendezvousClientState::Punching => {
                if self.keepalive_due(now_seconds) {
                    match self.role {
                        Some(RendezvousClientRole::Host) => {
                            self.queue_host_keepalive(now_seconds);
                        }
                        Some(RendezvousClientRole::Client) => {
                            self.queue_client_keepalive(now_seconds);
                        }
                        None => {}
                    }
                }

                if self.peer_punch_due(now_seconds) {
                    self.queue_peer_punch(now_seconds);
                }
            }
        }
    }

    pub fn handle_rendezvous_message(
        &mut self,
        from_addr: SocketAddr,
        message: RendezvousToGameMessage,
        now_seconds: f32,
    ) {
        if from_addr != self.config.server_addr {
            println!(
                "[RENDEZVOUS CLIENT] Ignoring rendezvous message from unexpected addr={} expected={}: {:?}",
                from_addr,
                self.config.server_addr,
                message
            );
            return;
        }

        match message {
            RendezvousToGameMessage::HostRegistered {
                room_code,
                observed_addr,
            } => {
                self.handle_host_registered(room_code, observed_addr, now_seconds);
            }
            RendezvousToGameMessage::RoomResolved {
                room_code,
                host_addr,
                client_observed_addr,
            } => {
                self.handle_room_resolved(room_code, host_addr, client_observed_addr, now_seconds);
            }
            RendezvousToGameMessage::ClientCandidateForHost {
                room_code,
                client_addr,
                client_nonce,
            } => {
                self.handle_client_candidate_for_host(
                    room_code,
                    client_addr,
                    client_nonce,
                    now_seconds,
                );
            }
            RendezvousToGameMessage::Rejected { reason } => {
                self.fail(reason);
            }
        }
    }

    pub fn handle_peer_punch(
        &mut self,
        from_addr: SocketAddr,
        message: PeerPunchMessage,
        now_seconds: f32,
    ) {
        let expected_room_code = self.room_code.clone();

        match message {
            PeerPunchMessage::Punch { room_code, nonce } => {
                if !self.room_matches(&room_code) {
                    println!(
                        "[UDP PUNCH] Ignoring Punch from {} for room={} expected={:?}",
                        from_addr,
                        room_code,
                        expected_room_code
                    );
                    return;
                }

                match self.role {
                    Some(RendezvousClientRole::Host) => {
                        self.client_addr = Some(from_addr);
                    }
                    Some(RendezvousClientRole::Client) => {
                        self.host_addr = Some(from_addr);
                    }
                    None => {}
                }

                self.queue_peer_punch_to(
                    from_addr,
                    PeerPunchMessage::PunchAck {
                        room_code: normalize_room_code(&room_code),
                        nonce,
                    },
                );

                self.state = RendezvousClientState::DirectReady;
                self.last_peer_punch_seconds = now_seconds;

                println!(
                    "[UDP PUNCH] Received Punch from {} room={} nonce={} -> DirectReady",
                    from_addr,
                    room_code,
                    nonce
                );
            }
            PeerPunchMessage::PunchAck { room_code, nonce } => {
                if !self.room_matches(&room_code) {
                    println!(
                        "[UDP PUNCH] Ignoring PunchAck from {} for room={} expected={:?}",
                        from_addr,
                        room_code,
                        expected_room_code
                    );
                    return;
                }

                match self.role {
                    Some(RendezvousClientRole::Host) => {
                        self.client_addr = Some(from_addr);
                    }
                    Some(RendezvousClientRole::Client) => {
                        self.host_addr = Some(from_addr);
                    }
                    None => {}
                }

                self.state = RendezvousClientState::DirectReady;
                self.last_peer_punch_seconds = now_seconds;

                println!(
                    "[UDP PUNCH] Received PunchAck from {} room={} nonce={} -> DirectReady",
                    from_addr,
                    room_code,
                    nonce
                );
            }
        }
    }

    pub fn reset(&mut self) {
        self.state = RendezvousClientState::Idle;
        self.role = None;
        self.room_code = None;
        self.host_nonce = None;
        self.client_nonce = None;
        self.observed_addr = None;
        self.host_addr = None;
        self.client_addr = None;
        self.started_seconds = 0.0;
        self.last_rendezvous_send_seconds = -self.config.retry_interval_seconds;
        self.last_keepalive_seconds = -self.config.keepalive_interval_seconds;
        self.last_peer_punch_seconds = -self.config.peer_punch_interval_seconds;
        self.outbound.clear();
    }

    fn handle_host_registered(
        &mut self,
        room_code: String,
        observed_addr: SocketAddr,
        now_seconds: f32,
    ) {
        if self.role != Some(RendezvousClientRole::Host) {
            println!(
                "[RENDEZVOUS CLIENT] Ignoring HostRegistered while role={:?}",
                self.role
            );
            return;
        }

        if !self.room_matches(&room_code) {
            println!(
                "[RENDEZVOUS CLIENT] Ignoring HostRegistered for room={} expected={:?}",
                room_code,
                self.room_code
            );
            return;
        }

        self.observed_addr = Some(observed_addr);
        self.state = RendezvousClientState::HostRegistered;
        self.last_keepalive_seconds = now_seconds;

        println!(
            "[RENDEZVOUS CLIENT] Host registered room={} observed_addr={}",
            normalize_room_code(&room_code),
            observed_addr
        );
    }

    fn handle_room_resolved(
        &mut self,
        room_code: String,
        host_addr: SocketAddr,
        client_observed_addr: SocketAddr,
        now_seconds: f32,
    ) {
        if self.role != Some(RendezvousClientRole::Client) {
            println!(
                "[RENDEZVOUS CLIENT] Ignoring RoomResolved while role={:?}",
                self.role
            );
            return;
        }

        if !self.room_matches(&room_code) {
            println!(
                "[RENDEZVOUS CLIENT] Ignoring RoomResolved for room={} expected={:?}",
                room_code,
                self.room_code
            );
            return;
        }

        self.host_addr = Some(host_addr);
        self.observed_addr = Some(client_observed_addr);
        self.state = RendezvousClientState::Punching;
        self.last_keepalive_seconds = now_seconds - self.config.keepalive_interval_seconds;
        self.last_peer_punch_seconds = now_seconds - self.config.peer_punch_interval_seconds;

        println!(
            "[RENDEZVOUS CLIENT] Room resolved room={} host_addr={} client_observed_addr={}",
            normalize_room_code(&room_code),
            host_addr,
            client_observed_addr
        );

        self.queue_peer_punch(now_seconds);
    }

    fn handle_client_candidate_for_host(
        &mut self,
        room_code: String,
        client_addr: SocketAddr,
        client_nonce: u64,
        now_seconds: f32,
    ) {
        if self.role != Some(RendezvousClientRole::Host) {
            println!(
                "[RENDEZVOUS CLIENT] Ignoring ClientCandidateForHost while role={:?}",
                self.role
            );
            return;
        }

        if !self.room_matches(&room_code) {
            println!(
                "[RENDEZVOUS CLIENT] Ignoring ClientCandidateForHost for room={} expected={:?}",
                room_code,
                self.room_code
            );
            return;
        }

        self.client_addr = Some(client_addr);
        self.client_nonce = Some(client_nonce);
        self.state = RendezvousClientState::Punching;
        self.last_keepalive_seconds = now_seconds - self.config.keepalive_interval_seconds;
        self.last_peer_punch_seconds = now_seconds - self.config.peer_punch_interval_seconds;

        println!(
            "[RENDEZVOUS CLIENT] Host received client candidate room={} client_addr={} client_nonce={}",
            normalize_room_code(&room_code),
            client_addr,
            client_nonce
        );

        self.queue_peer_punch(now_seconds);
    }

    fn reset_session_tracking(&mut self, now_seconds: f32) {
        self.state = RendezvousClientState::Idle;
        self.role = None;
        self.room_code = None;
        self.host_nonce = None;
        self.client_nonce = None;
        self.observed_addr = None;
        self.host_addr = None;
        self.client_addr = None;
        self.started_seconds = now_seconds;
        self.last_rendezvous_send_seconds = now_seconds - self.config.retry_interval_seconds;
        self.last_keepalive_seconds = now_seconds - self.config.keepalive_interval_seconds;
        self.last_peer_punch_seconds = now_seconds - self.config.peer_punch_interval_seconds;
        self.outbound.clear();
    }

    fn fail(&mut self, reason: String) {
        println!("[RENDEZVOUS CLIENT] Failed: {}", reason);
        self.state = RendezvousClientState::Failed(reason);
        self.outbound.clear();
    }

    fn is_terminal(&self) -> bool {
        matches!(
            self.state,
            RendezvousClientState::Idle
                | RendezvousClientState::DirectReady
                | RendezvousClientState::Failed(_)
        )
    }

    fn room_matches(&self, room_code: &str) -> bool {
        self.room_code
            .as_deref()
            .map(|expected| expected == normalize_room_code(room_code))
            .unwrap_or(false)
    }

    fn rendezvous_retry_due(&self, now_seconds: f32) -> bool {
        now_seconds - self.last_rendezvous_send_seconds >= self.config.retry_interval_seconds
    }

    fn keepalive_due(&self, now_seconds: f32) -> bool {
        now_seconds - self.last_keepalive_seconds >= self.config.keepalive_interval_seconds
    }

    fn peer_punch_due(&self, now_seconds: f32) -> bool {
        now_seconds - self.last_peer_punch_seconds >= self.config.peer_punch_interval_seconds
    }

    fn queue_host_register_retry(&mut self, now_seconds: f32) {
        let Some(room_code) = self.room_code.clone() else {
            return;
        };
        let Some(host_nonce) = self.host_nonce else {
            return;
        };

        self.queue_rendezvous_message(GameToRendezvousMessage::RegisterHost {
            protocol_version: NETWORK_PROTOCOL_VERSION,
            room_code,
            host_nonce,
        });

        self.last_rendezvous_send_seconds = now_seconds;
    }

    fn queue_client_resolve_retry(&mut self, now_seconds: f32) {
        let Some(room_code) = self.room_code.clone() else {
            return;
        };
        let Some(client_nonce) = self.client_nonce else {
            return;
        };

        self.queue_rendezvous_message(GameToRendezvousMessage::ResolveRoom {
            protocol_version: NETWORK_PROTOCOL_VERSION,
            room_code,
            client_nonce,
        });

        self.last_rendezvous_send_seconds = now_seconds;
    }

    fn queue_host_keepalive(&mut self, now_seconds: f32) {
        let Some(room_code) = self.room_code.clone() else {
            return;
        };
        let Some(host_nonce) = self.host_nonce else {
            return;
        };

        self.queue_rendezvous_message(GameToRendezvousMessage::HostKeepAlive {
            room_code,
            host_nonce,
        });

        self.last_keepalive_seconds = now_seconds;
    }

    fn queue_client_keepalive(&mut self, now_seconds: f32) {
        let Some(room_code) = self.room_code.clone() else {
            return;
        };
        let Some(client_nonce) = self.client_nonce else {
            return;
        };

        self.queue_rendezvous_message(GameToRendezvousMessage::ClientKeepAlive {
            room_code,
            client_nonce,
        });

        self.last_keepalive_seconds = now_seconds;
    }

    fn queue_peer_punch(&mut self, now_seconds: f32) {
        let Some(room_code) = self.room_code.clone() else {
            return;
        };

        let Some(target_addr) = self.peer_target_addr() else {
            return;
        };

        let nonce = match self.role {
            Some(RendezvousClientRole::Host) => self.host_nonce.or(self.client_nonce),
            Some(RendezvousClientRole::Client) => self.client_nonce.or(self.host_nonce),
            None => None,
        }
        .unwrap_or(0);

        self.queue_peer_punch_to(
            target_addr,
            PeerPunchMessage::Punch {
                room_code,
                nonce,
            },
        );

        self.last_peer_punch_seconds = now_seconds;
    }

    fn peer_target_addr(&self) -> Option<SocketAddr> {
        match self.role {
            Some(RendezvousClientRole::Host) => self.client_addr,
            Some(RendezvousClientRole::Client) => self.host_addr,
            None => None,
        }
    }

    fn queue_rendezvous_message(&mut self, message: GameToRendezvousMessage) {
        self.outbound.push_back(RendezvousClientOutboundDatagram {
            target_addr: self.config.server_addr,
            payload: RendezvousClientOutboundPayload::ToRendezvous(message),
        });
    }

    fn queue_peer_punch_to(&mut self, target_addr: SocketAddr, message: PeerPunchMessage) {
        self.outbound.push_back(RendezvousClientOutboundDatagram {
            target_addr,
            payload: RendezvousClientOutboundPayload::PeerPunch(message),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(port: u16) -> SocketAddr {
        format!("127.0.0.1:{port}")
            .parse()
            .expect("test addr should parse")
    }

    fn client() -> RendezvousClient {
        RendezvousClient::new(RendezvousClientConfig::new(addr(40000)))
    }

    #[test]
    fn host_registration_queues_register_host_message() {
        let mut client = client();

        client.start_host_registration("abc123", 77, 1.0);

        assert_eq!(client.state(), &RendezvousClientState::RegisteringHost);
        assert_eq!(client.role(), Some(RendezvousClientRole::Host));
        assert_eq!(client.room_code(), Some("ABC123"));

        let outbound = client.drain_outbound();
        assert_eq!(outbound.len(), 1);
        assert_eq!(outbound[0].target_addr, addr(40000));
        assert_eq!(
            outbound[0].payload,
            RendezvousClientOutboundPayload::ToRendezvous(
                GameToRendezvousMessage::RegisterHost {
                    protocol_version: NETWORK_PROTOCOL_VERSION,
                    room_code: "ABC123".to_string(),
                    host_nonce: 77,
                }
            )
        );
    }

    #[test]
    fn host_registered_message_moves_host_to_registered_state() {
        let mut client = client();

        client.start_host_registration("ABC123", 77, 1.0);
        client.drain_outbound();

        client.handle_rendezvous_message(
            addr(40000),
            RendezvousToGameMessage::HostRegistered {
                room_code: "ABC123".to_string(),
                observed_addr: addr(61000),
            },
            2.0,
        );

        assert_eq!(client.state(), &RendezvousClientState::HostRegistered);
        assert_eq!(client.observed_addr(), Some(addr(61000)));
    }

    #[test]
    fn client_resolution_queues_resolve_room_message() {
        let mut client = client();

        client.start_room_resolution("abc123", 123, 1.0);

        assert_eq!(client.state(), &RendezvousClientState::ResolvingRoom);
        assert_eq!(client.role(), Some(RendezvousClientRole::Client));
        assert_eq!(client.room_code(), Some("ABC123"));

        let outbound = client.drain_outbound();
        assert_eq!(outbound.len(), 1);
        assert_eq!(
            outbound[0].payload,
            RendezvousClientOutboundPayload::ToRendezvous(
                GameToRendezvousMessage::ResolveRoom {
                    protocol_version: NETWORK_PROTOCOL_VERSION,
                    room_code: "ABC123".to_string(),
                    client_nonce: 123,
                }
            )
        );
    }

    #[test]
    fn room_resolved_moves_client_to_punching_and_queues_peer_punch() {
        let mut client = client();

        client.start_room_resolution("ABC123", 123, 1.0);
        client.drain_outbound();

        client.handle_rendezvous_message(
            addr(40000),
            RendezvousToGameMessage::RoomResolved {
                room_code: "ABC123".to_string(),
                host_addr: addr(61000),
                client_observed_addr: addr(62000),
            },
            2.0,
        );

        assert_eq!(client.state(), &RendezvousClientState::Punching);
        assert_eq!(client.host_addr(), Some(addr(61000)));
        assert_eq!(client.observed_addr(), Some(addr(62000)));

        let outbound = client.drain_outbound();
        assert_eq!(outbound.len(), 1);
        assert_eq!(outbound[0].target_addr, addr(61000));
        assert_eq!(
            outbound[0].payload,
            RendezvousClientOutboundPayload::PeerPunch(PeerPunchMessage::Punch {
                room_code: "ABC123".to_string(),
                nonce: 123,
            })
        );
    }

    #[test]
    fn host_client_candidate_moves_host_to_punching_and_queues_peer_punch() {
        let mut client = client();

        client.start_host_registration("ABC123", 77, 1.0);
        client.drain_outbound();

        client.handle_rendezvous_message(
            addr(40000),
            RendezvousToGameMessage::HostRegistered {
                room_code: "ABC123".to_string(),
                observed_addr: addr(61000),
            },
            2.0,
        );
        client.drain_outbound();

        client.handle_rendezvous_message(
            addr(40000),
            RendezvousToGameMessage::ClientCandidateForHost {
                room_code: "ABC123".to_string(),
                client_addr: addr(62000),
                client_nonce: 123,
            },
            3.0,
        );

        assert_eq!(client.state(), &RendezvousClientState::Punching);
        assert_eq!(client.client_addr(), Some(addr(62000)));

        let outbound = client.drain_outbound();
        assert_eq!(outbound.len(), 1);
        assert_eq!(outbound[0].target_addr, addr(62000));
        assert_eq!(
            outbound[0].payload,
            RendezvousClientOutboundPayload::PeerPunch(PeerPunchMessage::Punch {
                room_code: "ABC123".to_string(),
                nonce: 77,
            })
        );
    }

    #[test]
    fn punch_ack_moves_client_to_direct_ready() {
        let mut client = client();

        client.start_room_resolution("ABC123", 123, 1.0);
        client.drain_outbound();

        client.handle_rendezvous_message(
            addr(40000),
            RendezvousToGameMessage::RoomResolved {
                room_code: "ABC123".to_string(),
                host_addr: addr(61000),
                client_observed_addr: addr(62000),
            },
            2.0,
        );
        client.drain_outbound();

        client.handle_peer_punch(
            addr(61000),
            PeerPunchMessage::PunchAck {
                room_code: "ABC123".to_string(),
                nonce: 123,
            },
            2.2,
        );

        assert_eq!(client.state(), &RendezvousClientState::DirectReady);
        assert_eq!(client.host_addr(), Some(addr(61000)));
        assert!(!client.has_pending_outbound());
    }

    #[test]
    fn inbound_punch_moves_to_direct_ready_and_queues_ack() {
        let mut client = client();

        client.start_room_resolution("ABC123", 123, 1.0);
        client.drain_outbound();

        client.handle_rendezvous_message(
            addr(40000),
            RendezvousToGameMessage::RoomResolved {
                room_code: "ABC123".to_string(),
                host_addr: addr(61000),
                client_observed_addr: addr(62000),
            },
            2.0,
        );
        client.drain_outbound();

        client.handle_peer_punch(
            addr(61000),
            PeerPunchMessage::Punch {
                room_code: "ABC123".to_string(),
                nonce: 77,
            },
            2.2,
        );

        assert_eq!(client.state(), &RendezvousClientState::DirectReady);
        assert_eq!(client.host_addr(), Some(addr(61000)));

        let outbound = client.drain_outbound();
        assert_eq!(outbound.len(), 1);
        assert_eq!(outbound[0].target_addr, addr(61000));
        assert_eq!(
            outbound[0].payload,
            RendezvousClientOutboundPayload::PeerPunch(PeerPunchMessage::PunchAck {
                room_code: "ABC123".to_string(),
                nonce: 77,
            })
        );
    }

    #[test]
    fn host_registered_state_sends_keepalive_when_due() {
        let mut client = client();

        client.start_host_registration("ABC123", 77, 1.0);
        client.drain_outbound();

        client.handle_rendezvous_message(
            addr(40000),
            RendezvousToGameMessage::HostRegistered {
                room_code: "ABC123".to_string(),
                observed_addr: addr(61000),
            },
            2.0,
        );
        client.drain_outbound();

        client.tick(7.1);

        let outbound = client.drain_outbound();
        assert_eq!(outbound.len(), 1);
        assert_eq!(
            outbound[0].payload,
            RendezvousClientOutboundPayload::ToRendezvous(
                GameToRendezvousMessage::HostKeepAlive {
                    room_code: "ABC123".to_string(),
                    host_nonce: 77,
                }
            )
        );
    }

    #[test]
    fn registering_host_retries_when_due() {
        let mut client = client();

        client.start_host_registration("ABC123", 77, 1.0);
        client.drain_outbound();

        client.tick(1.25);
        assert!(!client.has_pending_outbound());

        client.tick(1.51);

        let outbound = client.drain_outbound();
        assert_eq!(outbound.len(), 1);
        assert_eq!(
            outbound[0].payload,
            RendezvousClientOutboundPayload::ToRendezvous(
                GameToRendezvousMessage::RegisterHost {
                    protocol_version: NETWORK_PROTOCOL_VERSION,
                    room_code: "ABC123".to_string(),
                    host_nonce: 77,
                }
            )
        );
    }

    #[test]
    fn rejected_message_moves_to_failed_state_and_clears_outbound() {
        let mut client = client();

        client.start_room_resolution("ABC123", 123, 1.0);
        assert!(client.has_pending_outbound());

        client.handle_rendezvous_message(
            addr(40000),
            RendezvousToGameMessage::Rejected {
                reason: "Room not found".to_string(),
            },
            1.5,
        );

        assert_eq!(
            client.state(),
            &RendezvousClientState::Failed("Room not found".to_string())
        );
        assert!(!client.has_pending_outbound());
    }

    #[test]
    fn invalid_room_code_fails_without_outbound() {
        let mut client = client();

        client.start_room_resolution("ABC-123", 123, 1.0);

        match client.state() {
            RendezvousClientState::Failed(reason) => {
                assert!(reason.contains("Invalid room code"));
            }
            other => panic!("expected failed state, got {:?}", other),
        }

        assert!(!client.has_pending_outbound());
    }

    #[test]
    fn unexpected_rendezvous_sender_is_ignored() {
        let mut client = client();

        client.start_host_registration("ABC123", 77, 1.0);
        client.drain_outbound();

        client.handle_rendezvous_message(
            addr(49999),
            RendezvousToGameMessage::HostRegistered {
                room_code: "ABC123".to_string(),
                observed_addr: addr(61000),
            },
            2.0,
        );

        assert_eq!(client.state(), &RendezvousClientState::RegisteringHost);
        assert_eq!(client.observed_addr(), None);
    }

    #[test]
    fn mismatched_room_punch_is_ignored() {
        let mut client = client();

        client.start_room_resolution("ABC123", 123, 1.0);
        client.drain_outbound();

        client.handle_rendezvous_message(
            addr(40000),
            RendezvousToGameMessage::RoomResolved {
                room_code: "ABC123".to_string(),
                host_addr: addr(61000),
                client_observed_addr: addr(62000),
            },
            2.0,
        );
        client.drain_outbound();

        client.handle_peer_punch(
            addr(61000),
            PeerPunchMessage::PunchAck {
                room_code: "OTHER".to_string(),
                nonce: 123,
            },
            2.2,
        );

        assert_eq!(client.state(), &RendezvousClientState::Punching);
    }

    #[test]
    fn resolving_room_times_out() {
        let mut client = client();

        client.start_room_resolution("ABC123", 123, 1.0);
        client.drain_outbound();

        client.tick(11.1);

        match client.state() {
            RendezvousClientState::Failed(reason) => {
                assert!(reason.contains("timed out"));
            }
            other => panic!("expected failed state, got {:?}", other),
        }
    }
}
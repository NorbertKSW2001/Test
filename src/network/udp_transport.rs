use std::io;
use std::net::{SocketAddr, UdpSocket};

use serde::{Deserialize, Serialize};

use crate::network::messages::{ClientToHostMessage, HostToClientMessage};
use crate::network::rendezvous::protocol::{
    GameToRendezvousMessage,
    PeerPunchMessage,
    PeerPunchWireMessage,
    RendezvousClientWireMessage,
    RendezvousServerWireMessage,
    RendezvousToGameMessage,
};

pub const DEV_HOST_BIND_ADDR: &str = "127.0.0.1:40000";
pub const DEV_CLIENT_BIND_ADDR: &str = "127.0.0.1:0";
pub const DEV_ROOM_CODE: &str = "LOCAL1";

pub const INTERNET_HOST_BIND_ADDR: &str = "0.0.0.0:0";
pub const INTERNET_CLIENT_BIND_ADDR: &str = "0.0.0.0:0";

const MAX_DATAGRAM_SIZE: usize = 64 * 1024;

#[derive(Debug)]
pub enum UdpTransportError {
    Io(io::Error),
    Serialize(serde_json::Error),
    Deserialize(serde_json::Error),
    InvalidAddress(String),
}

impl From<io::Error> for UdpTransportError {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}

impl From<serde_json::Error> for UdpTransportError {
    fn from(value: serde_json::Error) -> Self {
        Self::Serialize(value)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ClientWireMessage {
    message: ClientToHostMessage,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct HostWireMessage {
    message: HostToClientMessage,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", content = "payload")]
enum UdpWireMessage {
    ClientToHost(ClientToHostMessage),
    HostToClient(HostToClientMessage),
    PeerPunch(PeerPunchMessage),
    GameToRendezvous(GameToRendezvousMessage),
    RendezvousToGame(RendezvousToGameMessage),
}

#[derive(Debug, Clone)]
pub struct ReceivedClientMessage {
    pub from_addr: SocketAddr,
    pub message: ClientToHostMessage,
}

#[derive(Debug, Clone)]
pub struct ReceivedHostMessage {
    pub from_addr: SocketAddr,
    pub message: HostToClientMessage,
}

#[derive(Debug, Clone)]
pub struct ReceivedPeerPunchMessage {
    pub from_addr: SocketAddr,
    pub message: PeerPunchMessage,
}

#[derive(Debug, Clone)]
pub struct ReceivedRendezvousMessage {
    pub from_addr: SocketAddr,
    pub message: RendezvousToGameMessage,
}

#[derive(Debug, Clone)]
pub struct ReceivedUnexpectedGameToRendezvousMessage {
    pub from_addr: SocketAddr,
    pub message: GameToRendezvousMessage,
}

#[derive(Debug, Clone)]
pub enum UdpHostInboundDatagram {
    ClientMessage(ReceivedClientMessage),
    PeerPunch(ReceivedPeerPunchMessage),
    RendezvousMessage(ReceivedRendezvousMessage),
    UnexpectedHostMessage(ReceivedHostMessage),
    UnexpectedGameToRendezvousMessage(ReceivedUnexpectedGameToRendezvousMessage),
}

#[derive(Debug, Clone)]
pub enum UdpClientInboundDatagram {
    HostMessage(ReceivedHostMessage),
    PeerPunch(ReceivedPeerPunchMessage),
    RendezvousMessage(ReceivedRendezvousMessage),
    UnexpectedClientMessage(ReceivedClientMessage),
    UnexpectedGameToRendezvousMessage(ReceivedUnexpectedGameToRendezvousMessage),
}

#[derive(Debug)]
pub struct UdpHostTransport {
    socket: UdpSocket,
    bind_addr: SocketAddr,
}

#[derive(Debug)]
pub struct UdpClientTransport {
    socket: UdpSocket,
    local_addr: SocketAddr,
    host_addr: SocketAddr,
}

impl UdpHostTransport {
    pub fn bind_dev_localhost() -> Result<Self, UdpTransportError> {
        Self::bind(DEV_HOST_BIND_ADDR)
    }

    pub fn bind(bind_addr: &str) -> Result<Self, UdpTransportError> {
        let socket = UdpSocket::bind(bind_addr)?;
        socket.set_nonblocking(true)?;
        let bind_addr = socket.local_addr()?;

        println!("[UDP HOST] Listening on {}", bind_addr);

        Ok(Self { socket, bind_addr })
    }

    pub fn bind_addr(&self) -> SocketAddr {
        self.bind_addr
    }

    pub fn drain_inbound_datagrams(
        &mut self,
    ) -> Vec<Result<UdpHostInboundDatagram, UdpTransportError>> {
        let mut datagrams = Vec::new();
        let mut buffer = [0u8; MAX_DATAGRAM_SIZE];

        loop {
            match self.socket.recv_from(&mut buffer) {
                Ok((size, from_addr)) => {
                    let payload = &buffer[..size];

                    match parse_udp_wire_message(payload) {
                        Ok(UdpWireMessage::ClientToHost(message)) => {
                            datagrams.push(Ok(UdpHostInboundDatagram::ClientMessage(
                                ReceivedClientMessage { from_addr, message },
                            )));
                        }
                        Ok(UdpWireMessage::PeerPunch(message)) => {
                            datagrams.push(Ok(UdpHostInboundDatagram::PeerPunch(
                                ReceivedPeerPunchMessage { from_addr, message },
                            )));
                        }
                        Ok(UdpWireMessage::RendezvousToGame(message)) => {
                            datagrams.push(Ok(UdpHostInboundDatagram::RendezvousMessage(
                                ReceivedRendezvousMessage { from_addr, message },
                            )));
                        }
                        Ok(UdpWireMessage::HostToClient(message)) => {
                            datagrams.push(Ok(UdpHostInboundDatagram::UnexpectedHostMessage(
                                ReceivedHostMessage { from_addr, message },
                            )));
                        }
                        Ok(UdpWireMessage::GameToRendezvous(message)) => {
                            datagrams.push(Ok(
                                UdpHostInboundDatagram::UnexpectedGameToRendezvousMessage(
                                    ReceivedUnexpectedGameToRendezvousMessage {
                                        from_addr,
                                        message,
                                    },
                                ),
                            ));
                        }
                        Err(error) => {
                            datagrams.push(Err(error));
                        }
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    break;
                }
                Err(error) => {
                    datagrams.push(Err(UdpTransportError::Io(error)));
                    break;
                }
            }
        }

        datagrams
    }

    pub fn drain_client_messages(
        &mut self,
    ) -> Vec<Result<ReceivedClientMessage, UdpTransportError>> {
        let mut messages = Vec::new();

        for inbound in self.drain_inbound_datagrams() {
            match inbound {
                Ok(UdpHostInboundDatagram::ClientMessage(received)) => {
                    messages.push(Ok(received));
                }
                Ok(UdpHostInboundDatagram::PeerPunch(received)) => {
                    println!(
                        "[UDP PUNCH] Host received peer punch from {} while draining gameplay messages: {:?}",
                        received.from_addr,
                        received.message
                    );
                }
                Ok(UdpHostInboundDatagram::RendezvousMessage(received)) => {
                    println!(
                        "[RENDEZVOUS CLIENT] Host received rendezvous message from {} while draining gameplay messages: {:?}",
                        received.from_addr,
                        received.message
                    );
                }
                Ok(UdpHostInboundDatagram::UnexpectedHostMessage(received)) => {
                    println!(
                        "[UDP HOST] Ignoring unexpected HostToClient wire message from {} while draining host inbound datagrams: {:?}",
                        received.from_addr,
                        received.message
                    );
                }
                Ok(UdpHostInboundDatagram::UnexpectedGameToRendezvousMessage(received)) => {
                    println!(
                        "[UDP HOST] Ignoring unexpected GameToRendezvous wire message from {} while draining host inbound datagrams: {:?}",
                        received.from_addr,
                        received.message
                    );
                }
                Err(error) => {
                    messages.push(Err(error));
                }
            }
        }

        messages
    }

    pub fn send_to_client(
        &self,
        client_addr: SocketAddr,
        message: &HostToClientMessage,
    ) -> Result<(), UdpTransportError> {
        let wire = UdpWireMessage::HostToClient(message.clone());
        let bytes = serde_json::to_vec(&wire)?;
        self.socket.send_to(&bytes, client_addr)?;
        Ok(())
    }

    pub fn send_peer_punch_to(
        &self,
        peer_addr: SocketAddr,
        message: &PeerPunchMessage,
    ) -> Result<(), UdpTransportError> {
        let wire = UdpWireMessage::PeerPunch(message.clone());
        let bytes = serde_json::to_vec(&wire)?;
        self.socket.send_to(&bytes, peer_addr)?;
        Ok(())
    }

    pub fn send_to_rendezvous(
        &self,
        rendezvous_addr: SocketAddr,
        message: &GameToRendezvousMessage,
    ) -> Result<(), UdpTransportError> {
        send_rendezvous_message_with_socket(&self.socket, rendezvous_addr, message)
    }
}

impl UdpClientTransport {
    pub fn connect_to_dev_localhost_host() -> Result<Self, UdpTransportError> {
        Self::connect(DEV_CLIENT_BIND_ADDR, DEV_HOST_BIND_ADDR)
    }

    pub fn connect(
        client_bind_addr: &str,
        host_addr: &str,
    ) -> Result<Self, UdpTransportError> {
        let socket = UdpSocket::bind(client_bind_addr)?;
        socket.set_nonblocking(true)?;

        let host_addr: SocketAddr = host_addr
            .parse()
            .map_err(|_| UdpTransportError::InvalidAddress(host_addr.to_string()))?;

        let local_addr = socket.local_addr()?;

        println!(
            "[UDP CLIENT] Bound on {}, target host {}",
            local_addr, host_addr
        );

        Ok(Self {
            socket,
            local_addr,
            host_addr,
        })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    pub fn host_addr(&self) -> SocketAddr {
        self.host_addr
    }

    pub fn set_host_addr(&mut self, host_addr: SocketAddr) {
        println!(
            "[UDP CLIENT] Updating target host from {} to {}",
            self.host_addr,
            host_addr
        );

        self.host_addr = host_addr;
    }

    pub fn drain_inbound_datagrams(
        &mut self,
    ) -> Vec<Result<UdpClientInboundDatagram, UdpTransportError>> {
        let mut datagrams = Vec::new();
        let mut buffer = [0u8; MAX_DATAGRAM_SIZE];

        loop {
            match self.socket.recv_from(&mut buffer) {
                Ok((size, from_addr)) => {
                    let payload = &buffer[..size];

                    match parse_udp_wire_message(payload) {
                        Ok(UdpWireMessage::HostToClient(message)) => {
                            datagrams.push(Ok(UdpClientInboundDatagram::HostMessage(
                                ReceivedHostMessage { from_addr, message },
                            )));
                        }
                        Ok(UdpWireMessage::PeerPunch(message)) => {
                            datagrams.push(Ok(UdpClientInboundDatagram::PeerPunch(
                                ReceivedPeerPunchMessage { from_addr, message },
                            )));
                        }
                        Ok(UdpWireMessage::RendezvousToGame(message)) => {
                            datagrams.push(Ok(UdpClientInboundDatagram::RendezvousMessage(
                                ReceivedRendezvousMessage { from_addr, message },
                            )));
                        }
                        Ok(UdpWireMessage::ClientToHost(message)) => {
                            datagrams.push(Ok(UdpClientInboundDatagram::UnexpectedClientMessage(
                                ReceivedClientMessage { from_addr, message },
                            )));
                        }
                        Ok(UdpWireMessage::GameToRendezvous(message)) => {
                            datagrams.push(Ok(
                                UdpClientInboundDatagram::UnexpectedGameToRendezvousMessage(
                                    ReceivedUnexpectedGameToRendezvousMessage {
                                        from_addr,
                                        message,
                                    },
                                ),
                            ));
                        }
                        Err(error) => {
                            datagrams.push(Err(error));
                        }
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    break;
                }
                Err(error) => {
                    datagrams.push(Err(UdpTransportError::Io(error)));
                    break;
                }
            }
        }

        datagrams
    }

    pub fn send_to_host(
        &self,
        message: &ClientToHostMessage,
    ) -> Result<(), UdpTransportError> {
        let wire = UdpWireMessage::ClientToHost(message.clone());
        let bytes = serde_json::to_vec(&wire)?;
        self.socket.send_to(&bytes, self.host_addr)?;
        Ok(())
    }

    pub fn send_peer_punch_to(
        &self,
        peer_addr: SocketAddr,
        message: &PeerPunchMessage,
    ) -> Result<(), UdpTransportError> {
        let wire = UdpWireMessage::PeerPunch(message.clone());
        let bytes = serde_json::to_vec(&wire)?;
        self.socket.send_to(&bytes, peer_addr)?;
        Ok(())
    }

    pub fn send_to_rendezvous(
        &self,
        rendezvous_addr: SocketAddr,
        message: &GameToRendezvousMessage,
    ) -> Result<(), UdpTransportError> {
        send_rendezvous_message_with_socket(&self.socket, rendezvous_addr, message)
    }

    pub fn drain_host_messages(
        &mut self,
    ) -> Vec<Result<ReceivedHostMessage, UdpTransportError>> {
        let mut messages = Vec::new();

        for inbound in self.drain_inbound_datagrams() {
            match inbound {
                Ok(UdpClientInboundDatagram::HostMessage(received)) => {
                    messages.push(Ok(received));
                }
                Ok(UdpClientInboundDatagram::PeerPunch(received)) => {
                    println!(
                        "[UDP PUNCH] Client received peer punch from {} while draining gameplay messages: {:?}",
                        received.from_addr,
                        received.message
                    );
                }
                Ok(UdpClientInboundDatagram::RendezvousMessage(received)) => {
                    println!(
                        "[RENDEZVOUS CLIENT] Client received rendezvous message from {} while draining gameplay messages: {:?}",
                        received.from_addr,
                        received.message
                    );
                }
                Ok(UdpClientInboundDatagram::UnexpectedClientMessage(received)) => {
                    println!(
                        "[UDP CLIENT] Ignoring unexpected ClientToHost wire message from {} while draining client inbound datagrams: {:?}",
                        received.from_addr,
                        received.message
                    );
                }
                Ok(UdpClientInboundDatagram::UnexpectedGameToRendezvousMessage(received)) => {
                    println!(
                        "[UDP CLIENT] Ignoring unexpected GameToRendezvous wire message from {} while draining client inbound datagrams: {:?}",
                        received.from_addr,
                        received.message
                    );
                }
                Err(error) => {
                    messages.push(Err(error));
                }
            }
        }

        messages
    }
}

fn send_rendezvous_message_with_socket(
    socket: &UdpSocket,
    rendezvous_addr: SocketAddr,
    message: &GameToRendezvousMessage,
) -> Result<(), UdpTransportError> {
    let wire = RendezvousClientWireMessage::new(message.clone());
    let bytes = wire.to_json_bytes().map_err(|error| match error {
        crate::network::rendezvous::protocol::RendezvousProtocolError::Serialize(error) => {
            UdpTransportError::Serialize(error)
        }
        crate::network::rendezvous::protocol::RendezvousProtocolError::Deserialize(error) => {
            UdpTransportError::Deserialize(error)
        }
    })?;

    socket.send_to(&bytes, rendezvous_addr)?;
    Ok(())
}

fn parse_udp_wire_message(payload: &[u8]) -> Result<UdpWireMessage, UdpTransportError> {
    match serde_json::from_slice::<UdpWireMessage>(payload) {
        Ok(wire) => return Ok(wire),
        Err(primary_error) => {
            if let Ok(wire) = serde_json::from_slice::<ClientWireMessage>(payload) {
                return Ok(UdpWireMessage::ClientToHost(wire.message));
            }

            if let Ok(wire) = serde_json::from_slice::<HostWireMessage>(payload) {
                return Ok(UdpWireMessage::HostToClient(wire.message));
            }

            if let Ok(wire) = serde_json::from_slice::<PeerPunchWireMessage>(payload) {
                return Ok(UdpWireMessage::PeerPunch(wire.message));
            }

            if let Ok(wire) = serde_json::from_slice::<RendezvousClientWireMessage>(payload) {
                return Ok(UdpWireMessage::GameToRendezvous(wire.message));
            }

            if let Ok(wire) = serde_json::from_slice::<RendezvousServerWireMessage>(payload) {
                return Ok(UdpWireMessage::RendezvousToGame(wire.message));
            }

            Err(UdpTransportError::Deserialize(primary_error))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::thread::sleep;
    use std::time::{Duration, Instant};

    use crate::network::dto::{
        JoinRejectedMessage,
        JoinRequestMessage,
    };
    use crate::network::messages::{
        ClientToHostMessage,
        HostToClientMessage,
    };
    use crate::network::runtime::NETWORK_PROTOCOL_VERSION;

    fn drain_host_until(
        transport: &mut UdpHostTransport,
    ) -> Vec<Result<UdpHostInboundDatagram, UdpTransportError>> {
        let deadline = Instant::now() + Duration::from_millis(100);

        loop {
            let datagrams = transport.drain_inbound_datagrams();
            if !datagrams.is_empty() || Instant::now() >= deadline {
                return datagrams;
            }

            sleep(Duration::from_millis(1));
        }
    }

    fn drain_client_until(
        transport: &mut UdpClientTransport,
    ) -> Vec<Result<UdpClientInboundDatagram, UdpTransportError>> {
        let deadline = Instant::now() + Duration::from_millis(100);

        loop {
            let datagrams = transport.drain_inbound_datagrams();
            if !datagrams.is_empty() || Instant::now() >= deadline {
                return datagrams;
            }

            sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn dev_constants_remain_localhost_compatible() {
        assert_eq!(DEV_HOST_BIND_ADDR, "127.0.0.1:40000");
        assert_eq!(DEV_CLIENT_BIND_ADDR, "127.0.0.1:0");
        assert_eq!(DEV_ROOM_CODE, "LOCAL1");
    }

    #[test]
    fn internet_bind_defaults_use_ephemeral_public_interfaces() {
        assert_eq!(INTERNET_HOST_BIND_ADDR, "0.0.0.0:0");
        assert_eq!(INTERNET_CLIENT_BIND_ADDR, "0.0.0.0:0");
    }

    #[test]
    fn host_transport_can_bind_ephemeral_localhost() {
        let transport = UdpHostTransport::bind("127.0.0.1:0")
            .expect("host should bind an ephemeral localhost UDP port");

        assert!(transport.bind_addr().ip().is_loopback());
        assert_ne!(transport.bind_addr().port(), 0);
    }

    #[test]
    fn client_transport_can_target_host_bound_addr() {
        let host = UdpHostTransport::bind("127.0.0.1:0")
            .expect("host should bind an ephemeral localhost UDP port");
        let host_addr = host.bind_addr().to_string();

        let client = UdpClientTransport::connect("127.0.0.1:0", &host_addr)
            .expect("client should bind and target the host address");

        assert!(client.local_addr().ip().is_loopback());
        assert_ne!(client.local_addr().port(), 0);
        assert_eq!(client.host_addr(), host.bind_addr());
    }

    #[test]
    fn client_transport_rejects_invalid_host_addr() {
        let error = UdpClientTransport::connect("127.0.0.1:0", "not-a-socket-addr")
            .expect_err("invalid host address should be rejected");

        match error {
            UdpTransportError::InvalidAddress(value) => {
                assert_eq!(value, "not-a-socket-addr");
            }
            other => panic!("expected InvalidAddress, got {:?}", other),
        }
    }

    #[test]
    fn client_gameplay_message_round_trips_through_top_level_wire_envelope() {
        let mut host = UdpHostTransport::bind("127.0.0.1:0")
            .expect("host should bind an ephemeral localhost UDP port");
        let host_addr = host.bind_addr().to_string();

        let client = UdpClientTransport::connect("127.0.0.1:0", &host_addr)
            .expect("client should bind and target host");

        let message = ClientToHostMessage::JoinRequest(JoinRequestMessage {
            requested_name: "Client Player".to_string(),
            client_protocol_version: NETWORK_PROTOCOL_VERSION,
        });

        client
            .send_to_host(&message)
            .expect("client gameplay send should succeed");

        let datagrams = drain_host_until(&mut host);

        assert_eq!(datagrams.len(), 1);

        match &datagrams[0] {
            Ok(UdpHostInboundDatagram::ClientMessage(received)) => {
                assert_eq!(received.message, message);
                assert_eq!(received.from_addr, client.local_addr());
            }
            other => panic!("expected client gameplay datagram, got {:?}", other),
        }
    }

    #[test]
    fn host_gameplay_message_round_trips_through_top_level_wire_envelope() {
        let host = UdpHostTransport::bind("127.0.0.1:0")
            .expect("host should bind an ephemeral localhost UDP port");
        let host_addr = host.bind_addr().to_string();

        let mut client = UdpClientTransport::connect("127.0.0.1:0", &host_addr)
            .expect("client should bind and target host");

        let message = HostToClientMessage::JoinRejected(JoinRejectedMessage {
            reason: "test rejection".to_string(),
        });

        host.send_to_client(client.local_addr(), &message)
            .expect("host gameplay send should succeed");

        let datagrams = drain_client_until(&mut client);

        assert_eq!(datagrams.len(), 1);

        match &datagrams[0] {
            Ok(UdpClientInboundDatagram::HostMessage(received)) => {
                assert_eq!(received.message, message);
                assert_eq!(received.from_addr, host.bind_addr());
            }
            other => panic!("expected host gameplay datagram, got {:?}", other),
        }
    }

    #[test]
    fn client_peer_punch_is_visible_to_host_punch_aware_drain() {
        let mut host = UdpHostTransport::bind("127.0.0.1:0")
            .expect("host should bind an ephemeral localhost UDP port");
        let host_addr = host.bind_addr().to_string();

        let client = UdpClientTransport::connect("127.0.0.1:0", &host_addr)
            .expect("client should bind and target host");

        let punch = PeerPunchMessage::Punch {
            room_code: "ABC123".to_string(),
            nonce: 123,
        };

        client
            .send_peer_punch_to(host.bind_addr(), &punch)
            .expect("client peer punch should send");

        let datagrams = drain_host_until(&mut host);

        assert_eq!(datagrams.len(), 1);

        match &datagrams[0] {
            Ok(UdpHostInboundDatagram::PeerPunch(received)) => {
                assert_eq!(received.message, punch);
                assert_eq!(received.from_addr, client.local_addr());
            }
            other => panic!("expected host peer punch datagram, got {:?}", other),
        }
    }

    #[test]
    fn host_peer_punch_is_visible_to_client_punch_aware_drain() {
        let host = UdpHostTransport::bind("127.0.0.1:0")
            .expect("host should bind an ephemeral localhost UDP port");
        let host_addr = host.bind_addr().to_string();

        let mut client = UdpClientTransport::connect("127.0.0.1:0", &host_addr)
            .expect("client should bind and target host");

        let punch = PeerPunchMessage::PunchAck {
            room_code: "ABC123".to_string(),
            nonce: 456,
        };

        host.send_peer_punch_to(client.local_addr(), &punch)
            .expect("host peer punch should send");

        let datagrams = drain_client_until(&mut client);

        assert_eq!(datagrams.len(), 1);

        match &datagrams[0] {
            Ok(UdpClientInboundDatagram::PeerPunch(received)) => {
                assert_eq!(received.message, punch);
                assert_eq!(received.from_addr, host.bind_addr());
            }
            other => panic!("expected client peer punch datagram, got {:?}", other),
        }
    }

    #[test]
    fn host_transport_sends_rendezvous_message_using_server_compatible_wire_format() {
        let server_socket = UdpSocket::bind("127.0.0.1:0")
            .expect("fake rendezvous server should bind");
        server_socket
            .set_nonblocking(true)
            .expect("fake rendezvous server should be nonblocking");

        let host = UdpHostTransport::bind("127.0.0.1:0")
            .expect("host should bind an ephemeral localhost UDP port");

        let message = GameToRendezvousMessage::RegisterHost {
            protocol_version: NETWORK_PROTOCOL_VERSION,
            room_code: "ABC123".to_string(),
            host_nonce: 77,
        };

        host.send_to_rendezvous(server_socket.local_addr().unwrap(), &message)
            .expect("host should send rendezvous datagram");

        let mut buffer = [0u8; MAX_DATAGRAM_SIZE];
        let deadline = Instant::now() + Duration::from_millis(100);

        let (size, from_addr) = loop {
            match server_socket.recv_from(&mut buffer) {
                Ok(result) => break result,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        panic!("timed out waiting for rendezvous datagram");
                    }
                    sleep(Duration::from_millis(1));
                }
                Err(error) => panic!("unexpected recv error: {:?}", error),
            }
        };

        assert_eq!(from_addr, host.bind_addr());

        let parsed = RendezvousClientWireMessage::from_json_slice(&buffer[..size])
            .expect("rendezvous datagram should use NAT-3 server-compatible wire format");

        assert_eq!(parsed.message, message);
    }

    #[test]
    fn client_transport_sends_rendezvous_message_using_server_compatible_wire_format() {
        let server_socket = UdpSocket::bind("127.0.0.1:0")
            .expect("fake rendezvous server should bind");
        server_socket
            .set_nonblocking(true)
            .expect("fake rendezvous server should be nonblocking");

        let host = UdpHostTransport::bind("127.0.0.1:0")
            .expect("host should bind an ephemeral localhost UDP port");
        let host_addr = host.bind_addr().to_string();

        let client = UdpClientTransport::connect("127.0.0.1:0", &host_addr)
            .expect("client should bind and target host");

        let message = GameToRendezvousMessage::ResolveRoom {
            protocol_version: NETWORK_PROTOCOL_VERSION,
            room_code: "ABC123".to_string(),
            client_nonce: 123,
        };

        client
            .send_to_rendezvous(server_socket.local_addr().unwrap(), &message)
            .expect("client should send rendezvous datagram");

        let mut buffer = [0u8; MAX_DATAGRAM_SIZE];
        let deadline = Instant::now() + Duration::from_millis(100);

        let (size, from_addr) = loop {
            match server_socket.recv_from(&mut buffer) {
                Ok(result) => break result,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        panic!("timed out waiting for rendezvous datagram");
                    }
                    sleep(Duration::from_millis(1));
                }
                Err(error) => panic!("unexpected recv error: {:?}", error),
            }
        };

        assert_eq!(from_addr, client.local_addr());

        let parsed = RendezvousClientWireMessage::from_json_slice(&buffer[..size])
            .expect("rendezvous datagram should use NAT-3 server-compatible wire format");

        assert_eq!(parsed.message, message);
    }

    #[test]
    fn rendezvous_server_wire_message_is_visible_to_host_drain() {
        let mut host = UdpHostTransport::bind("127.0.0.1:0")
            .expect("host should bind an ephemeral localhost UDP port");

        let sender = UdpSocket::bind("127.0.0.1:0")
            .expect("fake rendezvous server should bind");

        let message = RendezvousToGameMessage::HostRegistered {
            room_code: "ABC123".to_string(),
            observed_addr: host.bind_addr(),
        };

        let wire = RendezvousServerWireMessage::new(message.clone());
        let bytes = wire
            .to_json_bytes()
            .expect("rendezvous server wire should serialize");

        sender
            .send_to(&bytes, host.bind_addr())
            .expect("rendezvous server datagram should send");

        let datagrams = drain_host_until(&mut host);

        assert_eq!(datagrams.len(), 1);

        match &datagrams[0] {
            Ok(UdpHostInboundDatagram::RendezvousMessage(received)) => {
                assert_eq!(received.message, message);
                assert_eq!(received.from_addr, sender.local_addr().unwrap());
            }
            other => panic!("expected rendezvous message datagram, got {:?}", other),
        }
    }

    #[test]
    fn rendezvous_server_wire_message_is_visible_to_client_drain() {
        let host = UdpHostTransport::bind("127.0.0.1:0")
            .expect("host should bind an ephemeral localhost UDP port");
        let host_addr = host.bind_addr().to_string();

        let mut client = UdpClientTransport::connect("127.0.0.1:0", &host_addr)
            .expect("client should bind and target host");

        let sender = UdpSocket::bind("127.0.0.1:0")
            .expect("fake rendezvous server should bind");

        let message = RendezvousToGameMessage::RoomResolved {
            room_code: "ABC123".to_string(),
            host_addr: host.bind_addr(),
            client_observed_addr: client.local_addr(),
        };

        let wire = RendezvousServerWireMessage::new(message.clone());
        let bytes = wire
            .to_json_bytes()
            .expect("rendezvous server wire should serialize");

        sender
            .send_to(&bytes, client.local_addr())
            .expect("rendezvous server datagram should send");

        let datagrams = drain_client_until(&mut client);

        assert_eq!(datagrams.len(), 1);

        match &datagrams[0] {
            Ok(UdpClientInboundDatagram::RendezvousMessage(received)) => {
                assert_eq!(received.message, message);
                assert_eq!(received.from_addr, sender.local_addr().unwrap());
            }
            other => panic!("expected rendezvous message datagram, got {:?}", other),
        }
    }

    #[test]
    fn top_level_rendezvous_to_game_wire_message_is_visible_to_client_drain() {
        let host = UdpHostTransport::bind("127.0.0.1:0")
            .expect("host should bind an ephemeral localhost UDP port");
        let host_addr = host.bind_addr().to_string();

        let mut client = UdpClientTransport::connect("127.0.0.1:0", &host_addr)
            .expect("client should bind and target host");

        let sender = UdpSocket::bind("127.0.0.1:0")
            .expect("sender should bind");

        let message = RendezvousToGameMessage::Rejected {
            reason: "test rejection".to_string(),
        };

        let wire = UdpWireMessage::RendezvousToGame(message.clone());
        let bytes = serde_json::to_vec(&wire)
            .expect("top-level rendezvous wire should serialize");

        sender
            .send_to(&bytes, client.local_addr())
            .expect("top-level rendezvous datagram should send");

        let datagrams = drain_client_until(&mut client);

        assert_eq!(datagrams.len(), 1);

        match &datagrams[0] {
            Ok(UdpClientInboundDatagram::RendezvousMessage(received)) => {
                assert_eq!(received.message, message);
                assert_eq!(received.from_addr, sender.local_addr().unwrap());
            }
            other => panic!("expected top-level rendezvous datagram, got {:?}", other),
        }
    }

    #[test]
    fn legacy_client_wire_message_is_still_accepted_by_host_drain() {
        let mut host = UdpHostTransport::bind("127.0.0.1:0")
            .expect("host should bind an ephemeral localhost UDP port");

        let sender = UdpSocket::bind("127.0.0.1:0")
            .expect("legacy sender should bind");

        let message = ClientToHostMessage::JoinRequest(JoinRequestMessage {
            requested_name: "Legacy Client".to_string(),
            client_protocol_version: NETWORK_PROTOCOL_VERSION,
        });

        let legacy_wire = ClientWireMessage {
            message: message.clone(),
        };

        let bytes = serde_json::to_vec(&legacy_wire)
            .expect("legacy client wire should serialize");

        sender
            .send_to(&bytes, host.bind_addr())
            .expect("legacy client datagram should send");

        let datagrams = drain_host_until(&mut host);

        assert_eq!(datagrams.len(), 1);

        match &datagrams[0] {
            Ok(UdpHostInboundDatagram::ClientMessage(received)) => {
                assert_eq!(received.message, message);
                assert_eq!(received.from_addr, sender.local_addr().unwrap());
            }
            other => panic!("expected legacy client gameplay datagram, got {:?}", other),
        }
    }

    #[test]
    fn legacy_host_wire_message_is_still_accepted_by_client_drain() {
        let host = UdpHostTransport::bind("127.0.0.1:0")
            .expect("host should bind an ephemeral localhost UDP port");
        let host_addr = host.bind_addr().to_string();

        let mut client = UdpClientTransport::connect("127.0.0.1:0", &host_addr)
            .expect("client should bind and target host");

        let sender = UdpSocket::bind("127.0.0.1:0")
            .expect("legacy sender should bind");

        let message = HostToClientMessage::JoinRejected(JoinRejectedMessage {
            reason: "legacy rejection".to_string(),
        });

        let legacy_wire = HostWireMessage {
            message: message.clone(),
        };

        let bytes = serde_json::to_vec(&legacy_wire)
            .expect("legacy host wire should serialize");

        sender
            .send_to(&bytes, client.local_addr())
            .expect("legacy host datagram should send");

        let datagrams = drain_client_until(&mut client);

        assert_eq!(datagrams.len(), 1);

        match &datagrams[0] {
            Ok(UdpClientInboundDatagram::HostMessage(received)) => {
                assert_eq!(received.message, message);
                assert_eq!(received.from_addr, sender.local_addr().unwrap());
            }
            other => panic!("expected legacy host gameplay datagram, got {:?}", other),
        }
    }

    #[test]
    fn legacy_peer_punch_wire_message_is_accepted_by_host_drain() {
        let mut host = UdpHostTransport::bind("127.0.0.1:0")
            .expect("host should bind an ephemeral localhost UDP port");

        let sender = UdpSocket::bind("127.0.0.1:0")
            .expect("legacy punch sender should bind");

        let punch = PeerPunchMessage::Punch {
            room_code: "ABC123".to_string(),
            nonce: 999,
        };

        let legacy_wire = PeerPunchWireMessage {
            message: punch.clone(),
        };

        let bytes = serde_json::to_vec(&legacy_wire)
            .expect("legacy peer punch wire should serialize");

        sender
            .send_to(&bytes, host.bind_addr())
            .expect("legacy peer punch datagram should send");

        let datagrams = drain_host_until(&mut host);

        assert_eq!(datagrams.len(), 1);

        match &datagrams[0] {
            Ok(UdpHostInboundDatagram::PeerPunch(received)) => {
                assert_eq!(received.message, punch);
                assert_eq!(received.from_addr, sender.local_addr().unwrap());
            }
            other => panic!("expected legacy peer punch datagram, got {:?}", other),
        }
    }
}
use crate::network::ids::NetworkPlayerId;
use crate::network::messages::{ClientToHostMessage, HostToClientMessage};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkChannel {
    ReliableOrdered,
    ReliableUnordered,
    UnreliableSequenced,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostRecipient {
    PendingClient,
    Player(NetworkPlayerId),
    Broadcast,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClientToHostPacket {
    pub from_player_id: Option<NetworkPlayerId>,
    pub channel: NetworkChannel,
    pub message: ClientToHostMessage,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HostToClientPacket {
    pub recipient: HostRecipient,
    pub channel: NetworkChannel,
    pub message: HostToClientMessage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportError {
    NotConnected,
    SendFailed(String),
    ReceiveFailed(String),
}

pub type TransportResult<T> = Result<T, TransportError>;

pub trait NetworkTransport {
    fn send_client_to_host(
        &mut self,
        packet: ClientToHostPacket,
    ) -> TransportResult<()>;

    fn send_host_to_client(
        &mut self,
        packet: HostToClientPacket,
    ) -> TransportResult<()>;

    fn drain_client_to_host(&mut self) -> Vec<ClientToHostPacket>;

    fn drain_host_to_client(&mut self) -> Vec<HostToClientPacket>;

    fn pending_client_to_host_count(&self) -> usize;

    fn pending_host_to_client_count(&self) -> usize;

    fn has_pending_packets(&self) -> bool {
        self.pending_client_to_host_count() > 0
            || self.pending_host_to_client_count() > 0
    }
}
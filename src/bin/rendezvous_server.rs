use std::env;
use std::io;
use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

mod network {
    pub mod runtime {
        pub const NETWORK_PROTOCOL_VERSION: u32 = 1;
    }

    pub mod rendezvous {
        pub mod protocol {
            include!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/src/network/rendezvous/protocol.rs"
            ));
        }

        pub mod server_state {
            include!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/src/network/rendezvous/server_state.rs"
            ));
        }
    }
}

use network::rendezvous::protocol::{
    RendezvousClientWireMessage,
    RendezvousProtocolError,
    RendezvousServerWireMessage,
};
use network::rendezvous::server_state::{
    RendezvousServerAction,
    RendezvousServerConfig,
    RendezvousServerState,
};

const DEFAULT_RENDEZVOUS_BIND_ADDR: &str = "0.0.0.0:40000";
const RENDEZVOUS_BIND_ADDR_ENV: &str = "WE_ROBOTS_RENDEZVOUS_BIND_ADDR";
const MAX_RENDEZVOUS_DATAGRAM_SIZE: usize = 64 * 1024;
const IDLE_EXPIRY_TICK_SECONDS: f32 = 1.0;

fn main() -> io::Result<()> {
    let bind_addr = rendezvous_bind_addr();

    println!(
        "[RENDEZVOUS SERVER] Starting We, Robots rendezvous server bind_addr={}",
        bind_addr
    );

    let socket = UdpSocket::bind(&bind_addr)?;
    socket.set_read_timeout(Some(Duration::from_secs_f32(IDLE_EXPIRY_TICK_SECONDS)))?;

    let actual_bind_addr = socket.local_addr()?;

    println!(
        "[RENDEZVOUS SERVER] Listening on {}. Set {} to override bind address.",
        actual_bind_addr,
        RENDEZVOUS_BIND_ADDR_ENV
    );

    let started_at = Instant::now();
    let mut state = RendezvousServerState::new(RendezvousServerConfig::default());
    let mut buffer = [0u8; MAX_RENDEZVOUS_DATAGRAM_SIZE];

    loop {
        let now_seconds = started_at.elapsed().as_secs_f32();

        match socket.recv_from(&mut buffer) {
            Ok((size, from_addr)) => {
                let payload = &buffer[..size];

                println!(
                    "[RENDEZVOUS SERVER] Received datagram bytes={} from={}",
                    size,
                    from_addr
                );

                handle_datagram(
                    &socket,
                    &mut state,
                    payload,
                    from_addr,
                    now_seconds,
                );
            }
            Err(error)
                if error.kind() == io::ErrorKind::WouldBlock
                    || error.kind() == io::ErrorKind::TimedOut =>
            {
                let expired = state.expire_stale_rooms(now_seconds);
                if expired > 0 {
                    println!(
                        "[RENDEZVOUS SERVER] Expired {} stale room(s). active_rooms={}",
                        expired,
                        state.room_count()
                    );
                }
            }
            Err(error) => {
                println!(
                    "[RENDEZVOUS SERVER] UDP receive error: {:?}. Continuing.",
                    error
                );
            }
        }
    }
}

fn rendezvous_bind_addr() -> String {
    env::var(RENDEZVOUS_BIND_ADDR_ENV)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_RENDEZVOUS_BIND_ADDR.to_string())
}

fn handle_datagram(
    socket: &UdpSocket,
    state: &mut RendezvousServerState,
    payload: &[u8],
    from_addr: SocketAddr,
    now_seconds: f32,
) {
    let parsed = RendezvousClientWireMessage::from_json_slice(payload);

    let message = match parsed {
        Ok(wire) => wire.message,
        Err(error) => {
            log_protocol_error(from_addr, &error);
            return;
        }
    };

    println!(
        "[RENDEZVOUS SERVER] Decoded message from={} message={:?}",
        from_addr,
        message
    );

    let actions = state.handle_message(from_addr, message, now_seconds);

    if actions.is_empty() {
        println!(
            "[RENDEZVOUS SERVER] No response actions generated for from={}",
            from_addr
        );
        return;
    }

    for action in actions {
        send_action(socket, action);
    }
}

fn send_action(socket: &UdpSocket, action: RendezvousServerAction) {
    let wire = RendezvousServerWireMessage::new(action.message.clone());

    let bytes = match wire.to_json_bytes() {
        Ok(bytes) => bytes,
        Err(error) => {
            println!(
                "[RENDEZVOUS SERVER] Failed to serialize response to {} message={:?} error={:?}",
                action.recipient_addr,
                action.message,
                error
            );
            return;
        }
    };

    match socket.send_to(&bytes, action.recipient_addr) {
        Ok(sent_bytes) => {
            println!(
                "[RENDEZVOUS SERVER] Sent response bytes={} to={} message={:?}",
                sent_bytes,
                action.recipient_addr,
                action.message
            );
        }
        Err(error) => {
            println!(
                "[RENDEZVOUS SERVER] Failed to send response to={} message={:?} error={:?}",
                action.recipient_addr,
                action.message,
                error
            );
        }
    }
}

fn log_protocol_error(from_addr: SocketAddr, error: &RendezvousProtocolError) {
    match error {
        RendezvousProtocolError::Serialize(error) => {
            println!(
                "[RENDEZVOUS SERVER] Unexpected serialize error while reading from={} error={:?}",
                from_addr,
                error
            );
        }
        RendezvousProtocolError::Deserialize(error) => {
            println!(
                "[RENDEZVOUS SERVER] Ignoring invalid rendezvous datagram from={} deserialize_error={:?}",
                from_addr,
                error
            );
        }
    }
}
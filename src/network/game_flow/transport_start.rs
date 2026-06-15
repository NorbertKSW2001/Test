use std::net::SocketAddr;

use crate::screens::main_menu::MainMenuState;

use crate::network::dto::JoinRequestMessage;
use crate::network::game_flow::GameNetwork;
use crate::network::messages::ClientToHostMessage;
use crate::network::rendezvous::client::{
    RendezvousClient,
    RendezvousClientConfig,
    RendezvousClientOutboundPayload,
    RendezvousClientState,
};
use crate::network::rendezvous::protocol::{
    PeerPunchMessage,
    RendezvousToGameMessage,
};
use crate::network::runtime::{
    ClientConnectionState,
    ClientNetworkRuntime,
    NetworkRuntime,
    NETWORK_PROTOCOL_VERSION,
};
use crate::network::udp_transport::{
    DEV_CLIENT_BIND_ADDR,
    DEV_HOST_BIND_ADDR,
    INTERNET_CLIENT_BIND_ADDR,
    INTERNET_HOST_BIND_ADDR,
    UdpClientInboundDatagram,
    UdpClientTransport,
    UdpHostTransport,
    UdpTransportError,
};

impl GameNetwork {
    pub fn start_dev_host(&mut self) -> Result<(), UdpTransportError> {
        self.start_host_with_bind_addr(DEV_HOST_BIND_ADDR)
    }

    pub fn start_host_with_bind_addr(
        &mut self,
        bind_addr: &str,
    ) -> Result<(), UdpTransportError> {
        let transport = UdpHostTransport::bind(bind_addr)?;

        self.reset_for_host_transport_start();
        self.udp_host_transport = Some(transport);

        Ok(())
    }

    pub fn start_internet_host_with_rendezvous(
        &mut self,
        rendezvous_addr: SocketAddr,
        room_code: &str,
        host_nonce: u64,
        now_seconds: f32,
    ) -> Result<(), UdpTransportError> {
        let transport = UdpHostTransport::bind(INTERNET_HOST_BIND_ADDR)?;

        self.reset_for_host_transport_start();
        self.udp_host_transport = Some(transport);

        let mut rendezvous_client =
            RendezvousClient::new(RendezvousClientConfig::new(rendezvous_addr));
        rendezvous_client.start_host_registration(room_code, host_nonce, now_seconds);
        self.rendezvous_client = Some(rendezvous_client);

        self.flush_host_rendezvous_outbound();

        if let Some(transport) = self.udp_host_transport.as_ref() {
            println!(
                "[RENDEZVOUS CLIENT] Internet host started local_bind={} rendezvous={} room={} host_nonce={}",
                transport.bind_addr(),
                rendezvous_addr,
                room_code,
                host_nonce
            );
        }

        Ok(())
    }

    pub fn start_dev_client_and_send_join(
        &mut self,
        network_runtime: &mut NetworkRuntime,
        requested_name: &str,
    ) -> Result<(), UdpTransportError> {
        self.start_client_with_host_addr_and_send_join(
            network_runtime,
            DEV_CLIENT_BIND_ADDR,
            DEV_HOST_BIND_ADDR,
            requested_name,
        )
    }

    pub fn start_client_with_host_addr_and_send_join(
        &mut self,
        network_runtime: &mut NetworkRuntime,
        client_bind_addr: &str,
        host_addr: &str,
        requested_name: &str,
    ) -> Result<(), UdpTransportError> {
        let transport = UdpClientTransport::connect(client_bind_addr, host_addr)?;

        self.reset_for_client_transport_start();
        self.udp_client_transport = Some(transport);

        self.send_udp_join_request(network_runtime, requested_name);

        Ok(())
    }

    pub fn start_internet_client_with_rendezvous(
        &mut self,
        network_runtime: &mut NetworkRuntime,
        rendezvous_addr: SocketAddr,
        room_code: &str,
        client_nonce: u64,
        requested_name: &str,
        now_seconds: f32,
    ) -> Result<(), UdpTransportError> {
        let transport = UdpClientTransport::connect(
            INTERNET_CLIENT_BIND_ADDR,
            "127.0.0.1:9",
        )?;

        self.reset_for_client_transport_start();
        self.udp_client_transport = Some(transport);
        self.pending_internet_join_requested_name = Some(requested_name.to_string());

        let mut rendezvous_client =
            RendezvousClient::new(RendezvousClientConfig::new(rendezvous_addr));
        rendezvous_client.start_room_resolution(room_code, client_nonce, now_seconds);
        self.rendezvous_client = Some(rendezvous_client);

        if let NetworkRuntime::Client(client_runtime) = network_runtime {
            client_runtime.connection_state = ClientConnectionState::ResolvingRoomCode;
        }

        self.flush_client_rendezvous_outbound();

        if let Some(transport) = self.udp_client_transport.as_ref() {
            println!(
                "[RENDEZVOUS CLIENT] Internet client started local_bind={} rendezvous={} room={} client_nonce={}",
                transport.local_addr(),
                rendezvous_addr,
                room_code,
                client_nonce
            );
        }

        Ok(())
    }

    pub(super) fn pump_client_rendezvous(
        &mut self,
        network_runtime: &mut NetworkRuntime,
        main_menu_state: &mut MainMenuState,
        now_seconds: f32,
    ) {
        let NetworkRuntime::Client(client_runtime) = network_runtime else {
            return;
        };

        if !matches!(
            client_runtime.connection_state,
            ClientConnectionState::ResolvingRoomCode | ClientConnectionState::PunchingThrough
        ) {
            return;
        }

        if self.rendezvous_client.is_none() {
            return;
        }

        self.tick_client_rendezvous(now_seconds);
        self.flush_client_rendezvous_outbound();

        let inbound_datagrams = {
            let Some(transport) = self.udp_client_transport.as_mut() else {
                return;
            };

            transport.drain_inbound_datagrams()
        };

        for inbound in inbound_datagrams {
            match inbound {
                Ok(UdpClientInboundDatagram::RendezvousMessage(received)) => {
                    println!(
                        "[RENDEZVOUS CLIENT] Client received rendezvous message from {}: {:?}",
                        received.from_addr,
                        received.message
                    );

                    self.handle_client_rendezvous_message_from_transport(
                        received.from_addr,
                        received.message,
                        now_seconds,
                    );
                }
                Ok(UdpClientInboundDatagram::PeerPunch(received)) => {
                    println!(
                        "[UDP PUNCH] Client received peer punch from {}: {:?}",
                        received.from_addr,
                        received.message
                    );

                    self.handle_client_peer_punch_from_transport(
                        received.from_addr,
                        received.message,
                        now_seconds,
                    );
                }
                Ok(UdpClientInboundDatagram::HostMessage(received)) => {
                    println!(
                        "[UDP CLIENT] Deferring unexpected host gameplay datagram during rendezvous from {}: {:?}",
                        received.from_addr,
                        received.message
                    );
                }
                Ok(UdpClientInboundDatagram::UnexpectedClientMessage(received)) => {
                    println!(
                        "[UDP CLIENT] Ignoring unexpected ClientToHost datagram during rendezvous from {}: {:?}",
                        received.from_addr,
                        received.message
                    );
                }
                Ok(UdpClientInboundDatagram::UnexpectedGameToRendezvousMessage(received)) => {
                    println!(
                        "[UDP CLIENT] Ignoring unexpected GameToRendezvous datagram during rendezvous from {}: {:?}",
                        received.from_addr,
                        received.message
                    );
                }
                Err(error) => {
                    println!("[UDP CLIENT] Rendezvous receive error: {:?}", error);
                    client_runtime.connection_state = ClientConnectionState::ConnectionFailed;
                    main_menu_state.set_status_message(
                        "UDP rendezvous receive error. See console for details.",
                    );
                    return;
                }
            }

            self.flush_client_rendezvous_outbound();
        }

        self.sync_client_runtime_with_rendezvous_state(client_runtime, main_menu_state);
        self.try_send_join_after_client_rendezvous_ready(client_runtime, main_menu_state);
    }

    pub(super) fn tick_host_rendezvous(&mut self, now_seconds: f32) {
        let Some(rendezvous_client) = self.rendezvous_client.as_mut() else {
            return;
        };

        rendezvous_client.tick(now_seconds);
    }

    pub(super) fn tick_client_rendezvous(&mut self, now_seconds: f32) {
        let Some(rendezvous_client) = self.rendezvous_client.as_mut() else {
            return;
        };

        rendezvous_client.tick(now_seconds);
    }

    pub(super) fn handle_host_rendezvous_message_from_transport(
        &mut self,
        from_addr: SocketAddr,
        message: RendezvousToGameMessage,
        now_seconds: f32,
    ) {
        let Some(rendezvous_client) = self.rendezvous_client.as_mut() else {
            println!(
                "[RENDEZVOUS CLIENT] Host received rendezvous message from {} but no coordinator is active: {:?}",
                from_addr,
                message
            );
            return;
        };

        rendezvous_client.handle_rendezvous_message(from_addr, message, now_seconds);
    }

    pub(super) fn handle_client_rendezvous_message_from_transport(
        &mut self,
        from_addr: SocketAddr,
        message: RendezvousToGameMessage,
        now_seconds: f32,
    ) {
        let Some(rendezvous_client) = self.rendezvous_client.as_mut() else {
            println!(
                "[RENDEZVOUS CLIENT] Client received rendezvous message from {} but no coordinator is active: {:?}",
                from_addr,
                message
            );
            return;
        };

        rendezvous_client.handle_rendezvous_message(from_addr, message, now_seconds);
    }

    pub(super) fn handle_host_peer_punch_from_transport(
        &mut self,
        from_addr: SocketAddr,
        message: PeerPunchMessage,
        now_seconds: f32,
    ) {
        let Some(rendezvous_client) = self.rendezvous_client.as_mut() else {
            println!(
                "[UDP PUNCH] Host received peer punch from {} but no rendezvous coordinator is active: {:?}",
                from_addr,
                message
            );
            return;
        };

        rendezvous_client.handle_peer_punch(from_addr, message, now_seconds);
    }

    pub(super) fn handle_client_peer_punch_from_transport(
        &mut self,
        from_addr: SocketAddr,
        message: PeerPunchMessage,
        now_seconds: f32,
    ) {
        let Some(rendezvous_client) = self.rendezvous_client.as_mut() else {
            println!(
                "[UDP PUNCH] Client received peer punch from {} but no rendezvous coordinator is active: {:?}",
                from_addr,
                message
            );
            return;
        };

        rendezvous_client.handle_peer_punch(from_addr, message, now_seconds);
    }

    pub(super) fn flush_host_rendezvous_outbound(&mut self) {
        let Some(transport) = self.udp_host_transport.as_ref() else {
            return;
        };

        let Some(rendezvous_client) = self.rendezvous_client.as_mut() else {
            return;
        };

        let outbound = rendezvous_client.drain_outbound();

        for datagram in outbound {
            match datagram.payload {
                RendezvousClientOutboundPayload::ToRendezvous(message) => {
                    match transport.send_to_rendezvous(datagram.target_addr, &message) {
                        Ok(()) => {
                            println!(
                                "[RENDEZVOUS CLIENT] Host sent rendezvous datagram to {}: {:?}",
                                datagram.target_addr,
                                message
                            );
                        }
                        Err(error) => {
                            println!(
                                "[RENDEZVOUS CLIENT] Host failed to send rendezvous datagram to {}: {:?} error={:?}",
                                datagram.target_addr,
                                message,
                                error
                            );
                        }
                    }
                }
                RendezvousClientOutboundPayload::PeerPunch(message) => {
                    match transport.send_peer_punch_to(datagram.target_addr, &message) {
                        Ok(()) => {
                            println!(
                                "[UDP PUNCH] Host sent peer punch datagram to {}: {:?}",
                                datagram.target_addr,
                                message
                            );
                        }
                        Err(error) => {
                            println!(
                                "[UDP PUNCH] Host failed to send peer punch datagram to {}: {:?} error={:?}",
                                datagram.target_addr,
                                message,
                                error
                            );
                        }
                    }
                }
            }
        }
    }

    pub(super) fn flush_client_rendezvous_outbound(&mut self) {
        let Some(transport) = self.udp_client_transport.as_ref() else {
            return;
        };

        let Some(rendezvous_client) = self.rendezvous_client.as_mut() else {
            return;
        };

        let outbound = rendezvous_client.drain_outbound();

        for datagram in outbound {
            match datagram.payload {
                RendezvousClientOutboundPayload::ToRendezvous(message) => {
                    match transport.send_to_rendezvous(datagram.target_addr, &message) {
                        Ok(()) => {
                            println!(
                                "[RENDEZVOUS CLIENT] Client sent rendezvous datagram to {}: {:?}",
                                datagram.target_addr,
                                message
                            );
                        }
                        Err(error) => {
                            println!(
                                "[RENDEZVOUS CLIENT] Client failed to send rendezvous datagram to {}: {:?} error={:?}",
                                datagram.target_addr,
                                message,
                                error
                            );
                        }
                    }
                }
                RendezvousClientOutboundPayload::PeerPunch(message) => {
                    match transport.send_peer_punch_to(datagram.target_addr, &message) {
                        Ok(()) => {
                            println!(
                                "[UDP PUNCH] Client sent peer punch datagram to {}: {:?}",
                                datagram.target_addr,
                                message
                            );
                        }
                        Err(error) => {
                            println!(
                                "[UDP PUNCH] Client failed to send peer punch datagram to {}: {:?} error={:?}",
                                datagram.target_addr,
                                message,
                                error
                            );
                        }
                    }
                }
            }
        }
    }

    fn sync_client_runtime_with_rendezvous_state(
        &mut self,
        client_runtime: &mut ClientNetworkRuntime,
        main_menu_state: &mut MainMenuState,
    ) {
        let Some(rendezvous_client) = self.rendezvous_client.as_ref() else {
            return;
        };

        match rendezvous_client.state() {
            RendezvousClientState::ResolvingRoom => {
                client_runtime.connection_state = ClientConnectionState::ResolvingRoomCode;
            }
            RendezvousClientState::Punching => {
                if client_runtime.connection_state != ClientConnectionState::PunchingThrough {
                    println!("[RENDEZVOUS CLIENT] Client is punching host endpoint...");
                    main_menu_state.set_status_message("Punching host endpoint...");
                }

                client_runtime.connection_state = ClientConnectionState::PunchingThrough;
            }
            RendezvousClientState::Failed(reason) => {
                println!("[RENDEZVOUS CLIENT] Client rendezvous failed: {}", reason);
                client_runtime.connection_state = ClientConnectionState::ConnectionFailed;
                main_menu_state.set_status_message(format!(
                    "Direct UDP connection failed: {}",
                    reason
                ));
            }
            RendezvousClientState::DirectReady
            | RendezvousClientState::Idle
            | RendezvousClientState::RegisteringHost
            | RendezvousClientState::HostRegistered => {}
        }
    }

    fn try_send_join_after_client_rendezvous_ready(
        &mut self,
        client_runtime: &mut ClientNetworkRuntime,
        main_menu_state: &mut MainMenuState,
    ) {
        if !matches!(
            client_runtime.connection_state,
            ClientConnectionState::ResolvingRoomCode | ClientConnectionState::PunchingThrough
        ) {
            return;
        }

        let Some(rendezvous_client) = self.rendezvous_client.as_ref() else {
            return;
        };

        if rendezvous_client.state() != &RendezvousClientState::DirectReady {
            return;
        }

        let Some(host_addr) = rendezvous_client.host_addr() else {
            println!(
                "[RENDEZVOUS CLIENT] DirectReady but no host endpoint is available"
            );
            return;
        };

        {
            let Some(transport) = self.udp_client_transport.as_mut() else {
                println!(
                    "[RENDEZVOUS CLIENT] DirectReady but no client transport is available"
                );
                client_runtime.connection_state = ClientConnectionState::ConnectionFailed;
                main_menu_state.set_status_message(
                    "Direct UDP connection failed: no client transport.",
                );
                return;
            };

            transport.set_host_addr(host_addr);
        }

        let requested_name = self
            .pending_internet_join_requested_name
            .clone()
            .unwrap_or_else(|| "Client Player".to_string());

        println!(
            "[RENDEZVOUS CLIENT] Direct UDP ready. Sending JoinRequest to {} as '{}'",
            host_addr,
            requested_name
        );

        main_menu_state.set_status_message("Direct UDP ready. Sending join request...");

        self.send_udp_join_request_for_client_runtime(client_runtime, &requested_name);
        self.pending_internet_join_requested_name = None;
    }

    fn reset_for_host_transport_start(&mut self) {
        self.reset();
    }

    fn reset_for_client_transport_start(&mut self) {
        self.reset();
    }

    fn send_udp_join_request(
        &self,
        network_runtime: &mut NetworkRuntime,
        requested_name: &str,
    ) {
        let NetworkRuntime::Client(client_runtime) = network_runtime else {
            println!("[UDP CLIENT] Cannot send JoinRequest: runtime is not client");
            return;
        };

        self.send_udp_join_request_for_client_runtime(client_runtime, requested_name);
    }

    fn send_udp_join_request_for_client_runtime(
        &self,
        client_runtime: &mut ClientNetworkRuntime,
        requested_name: &str,
    ) {
        let Some(transport) = self.udp_client_transport.as_ref() else {
            println!("[UDP CLIENT] Cannot send JoinRequest: no client transport");
            return;
        };

        client_runtime.connection_state = ClientConnectionState::WaitingForJoinAccepted;

        let message = ClientToHostMessage::JoinRequest(JoinRequestMessage {
            requested_name: requested_name.to_string(),
            client_protocol_version: NETWORK_PROTOCOL_VERSION,
        });

        match transport.send_to_host(&message) {
            Ok(()) => {
                println!(
                    "[UDP CLIENT] Sent JoinRequest as '{}' to {}",
                    requested_name,
                    transport.host_addr()
                );
            }
            Err(error) => {
                println!("[UDP CLIENT] Failed to send JoinRequest: {:?}", error);
                client_runtime.connection_state = ClientConnectionState::ConnectionFailed;
            }
        }
    }
}
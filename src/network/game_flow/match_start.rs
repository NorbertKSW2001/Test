use crate::map::loader::MapData;
use crate::network::dto::{
    RoleKindDto,
    StartMatchMessage,
};
use crate::network::game_flow::{
    build_match_setup_config,
    send_reliable_lifecycle_to_player,
    GameNetwork,
    MATCH_MAP_ID,
};
use crate::network::ids::{
    NetworkMessageSequence,
    NetworkPlayerId,
};
use crate::network::messages::HostToClientMessage;
use crate::network::reliability::ReliableLifecycleKind;
use crate::network::runtime::NetworkRuntime;
use crate::network::snapshot::{
    build_match_snapshot,
    role_kind_to_dto,
};
use crate::screens::in_match::{
    create_match_session_from_specs,
    private_role_for_network_player,
    MatchSession,
};
use crate::screens::lobby::{
    network_lobby_all_ready,
    network_lobby_match_player_specs,
    LobbySession,
};
use crate::systems::match_setup::HostRolePool;

impl GameNetwork {
    pub fn maybe_start_network_match(
        &mut self,
        network_runtime: &mut NetworkRuntime,
        lobby_session: Option<&LobbySession>,
        match_session: &mut Option<MatchSession>,
        match_map_data: &MapData,
        host_role_pool: &HostRolePool,
        now_seconds: f32,
    ) -> bool {
        if self.udp_host_transport.is_none() {
            return false;
        }

        if !matches!(network_runtime, NetworkRuntime::Host(_)) {
            return false;
        }

        let Some(lobby_session) = lobby_session else {
            return false;
        };

        if self.network_match_start_sent {
            return false;
        }

        if match_session.is_some() {
            return false;
        }

        if !network_lobby_all_ready(lobby_session) {
            return false;
        }

        let player_specs = network_lobby_match_player_specs(lobby_session);

        if player_specs.is_empty() {
            return false;
        }

        println!(
            "[MATCH START] Network lobby all ready. Starting match with {} players.",
            player_specs.len()
        );

        let match_setup_config = build_match_setup_config(host_role_pool);

        let host_match_session = create_match_session_from_specs(
            match_map_data,
            &match_setup_config,
            &player_specs,
        );

        for role_record in &host_match_session.network_player_roles {
            println!(
                "[MATCH START] Host assigned NetworkPlayerId {} role {:?}",
                role_record.network_player_id.value(),
                role_record.role_kind
            );
        }

        let tick = {
            let NetworkRuntime::Host(host_runtime) = network_runtime else {
                return false;
            };

            host_runtime.advance_tick()
        };

        let initial_snapshot = build_match_snapshot(&host_match_session, tick);

        let clients: Vec<NetworkPlayerId> = self
            .udp_host_clients
            .iter()
            .map(|client| client.player_id)
            .collect();

        let mut lifecycle_payloads: Vec<(
            NetworkPlayerId,
            NetworkMessageSequence,
            HostToClientMessage,
        )> = Vec::new();

        for client_player_id in clients {
            let private_role = private_role_for_network_player(
                &host_match_session,
                client_player_id,
            )
            .map(role_kind_to_dto)
            .unwrap_or(RoleKindDto::Robot);

            let lifecycle_sequence = self.reliable_host_lifecycle.next_sequence();

            let start_match = StartMatchMessage {
                lifecycle_sequence,
                tick,
                match_map_id: MATCH_MAP_ID.to_string(),
                local_player_id: client_player_id,
                initial_snapshot: initial_snapshot.clone(),
                private_role,
            };

            lifecycle_payloads.push((
                client_player_id,
                lifecycle_sequence,
                HostToClientMessage::StartMatch(start_match),
            ));
        }

        {
            let GameNetwork {
                udp_host_transport,
                udp_host_clients,
                reliable_host_lifecycle,
                ..
            } = self;

            let Some(transport) = udp_host_transport.as_ref() else {
                return false;
            };

            for (recipient, sequence, message) in lifecycle_payloads {
                send_reliable_lifecycle_to_player(
                    transport,
                    udp_host_clients,
                    reliable_host_lifecycle,
                    recipient,
                    sequence,
                    ReliableLifecycleKind::StartMatch,
                    message,
                    now_seconds,
                );
            }
        }

        *match_session = Some(host_match_session);
        self.network_match_start_sent = true;
        self.match_snapshot_timer = 0.0;
        self.client_last_sent_vote_target = None;

        true
    }
}
use crate::network::game_flow::{
    GameNetwork,
    LOBBY_SNAPSHOT_INTERVAL_SECONDS,
    MATCH_BODY_REPORTED_SNAPSHOT_HZ,
    MATCH_ENDGAME_SNAPSHOT_HZ,
    MATCH_MEETING_SNAPSHOT_HZ,
    MATCH_PLAYING_SNAPSHOT_HZ,
    MATCH_VERDICT_SNAPSHOT_HZ,
};
use crate::network::messages::HostToClientMessage;
use crate::network::runtime::NetworkRuntime;
use crate::network::snapshot::{
    build_lobby_snapshot,
    build_match_snapshot,
};
use crate::screens::in_match::MatchSession;
use crate::screens::lobby::LobbySession;
use crate::systems::app_state::MatchState;
use crate::systems::match_setup::HostRolePool;

impl GameNetwork {
    pub fn broadcast_lobby_snapshots_if_due(
        &mut self,
        dt: f32,
        network_runtime: &mut NetworkRuntime,
        lobby_session: Option<&LobbySession>,
        host_role_pool: &HostRolePool,
    ) {
        let Some(transport) = self.udp_host_transport.as_ref() else {
            return;
        };

        let Some(session) = lobby_session else {
            return;
        };

        let NetworkRuntime::Host(host_runtime) = network_runtime else {
            return;
        };

        if self.udp_host_clients.is_empty() {
            return;
        }

        self.lobby_snapshot_timer += dt;

        if self.lobby_snapshot_timer < LOBBY_SNAPSHOT_INTERVAL_SECONDS {
            return;
        }

        self.lobby_snapshot_timer = 0.0;

        let tick = host_runtime.advance_tick();
        let snapshot = build_lobby_snapshot(session, host_role_pool, tick);
        let message = HostToClientMessage::LobbySnapshot(snapshot);

        for client in &self.udp_host_clients {
            if let Err(error) = transport.send_to_client(client.addr, &message) {
                println!(
                    "[UDP HOST] Failed to send LobbySnapshot to player {} at {}: {:?}",
                    client.player_id.value(),
                    client.addr,
                    error
                );
            }
        }
    }

    pub fn broadcast_match_snapshots_if_due(
        &mut self,
        dt: f32,
        network_runtime: &mut NetworkRuntime,
        match_session: Option<&MatchSession>,
    ) {
        let Some(transport) = self.udp_host_transport.as_ref() else {
            return;
        };

        let Some(session) = match_session else {
            return;
        };

        let NetworkRuntime::Host(host_runtime) = network_runtime else {
            return;
        };

        if self.udp_host_clients.is_empty() {
            return;
        }

        self.match_snapshot_timer += dt;

        let interval_seconds = match_snapshot_interval_seconds(session);

        if self.match_snapshot_timer < interval_seconds {
            return;
        }

        self.match_snapshot_timer = 0.0;

        let tick = host_runtime.advance_tick();
        let snapshot = build_match_snapshot(session, tick);
        let message = HostToClientMessage::MatchSnapshot(snapshot);

        for client in &self.udp_host_clients {
            if let Err(error) = transport.send_to_client(client.addr, &message) {
                println!(
                    "[UDP HOST] Failed to send MatchSnapshot to player {} at {}: {:?}",
                    client.player_id.value(),
                    client.addr,
                    error
                );
            }
        }
    }
}

fn match_snapshot_interval_seconds(session: &MatchSession) -> f32 {
    let hz = match &session.match_state {
        MatchState::Playing => MATCH_PLAYING_SNAPSHOT_HZ,
        MatchState::BodyReported(_) => MATCH_BODY_REPORTED_SNAPSHOT_HZ,
        MatchState::Meeting(_) => MATCH_MEETING_SNAPSHOT_HZ,
        MatchState::Verdict(_) => MATCH_VERDICT_SNAPSHOT_HZ,
        MatchState::EndGame(_) => MATCH_ENDGAME_SNAPSHOT_HZ,
    };

    1.0 / hz
}
use crate::map::grid::GameGrid;
use crate::map::loader::MapData;
use crate::network::game_flow::{
    ClientNetworkPumpOutcome,
    GameNetwork,
};
use crate::network::runtime::NetworkRuntime;
use crate::rendering::continuous_fov::VisibilityGeometry;
use crate::screens::in_match::MatchSession;
use crate::screens::lobby::LobbySession;
use crate::screens::main_menu::MainMenuState;
use crate::systems::match_setup::HostRolePool;
use crate::systems::victory::VictoryConfig;

impl GameNetwork {
    pub fn pump(
        &mut self,
        network_runtime: &mut NetworkRuntime,
        main_menu_state: &mut MainMenuState,
        lobby_session: &mut Option<LobbySession>,
        match_session: &mut Option<MatchSession>,
        lobby_map_data: &MapData,
        match_map_data: &MapData,
        lobby_grid: &GameGrid,
        match_grid: &GameGrid,
        match_visibility_geometry: &VisibilityGeometry,
        host_role_pool: &mut HostRolePool,
        victory_config: VictoryConfig,
        now_seconds: f32,
    ) -> ClientNetworkPumpOutcome {
        self.pump_udp_host(
            network_runtime,
            lobby_session,
            match_session,
            lobby_map_data,
            match_map_data,
            lobby_grid,
            match_grid,
            match_visibility_geometry,
            victory_config,
            now_seconds,
        );

        self.pump_client_rendezvous(
            network_runtime,
            main_menu_state,
            now_seconds,
        );

        let outcome = self.pump_udp_client(
            network_runtime,
            main_menu_state,
            lobby_session,
            match_session,
            lobby_map_data,
            match_map_data,
            host_role_pool,
            now_seconds,
        );

        self.process_host_local_meeting_chat(
            network_runtime,
            match_session,
            now_seconds,
        );

        self.drain_queued_voice_packets_to_playback_queue(now_seconds);
        self.retry_pending_reliable_lifecycle_events(now_seconds);
        self.pump_heartbeats(network_runtime, now_seconds);

        outcome
    }
}
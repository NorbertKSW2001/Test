use macroquad::prelude::*;

use crate::audio::engine::AudioEngine;
use crate::audio::events::AudioEvent;
use crate::entities::entity_manager::EntityManager;
use crate::entities::id::EntityId;
use crate::entities::role::Role;
use crate::map::grid::GameGrid;
use crate::map::loader::{Interactable, MapData, SpawnPoint};
use crate::network::dto::{InputStateMessage, LobbySnapshotMessage};
use crate::network::entity_map::NetworkEntityMap;
use crate::network::ids::{NetworkEntityId, NetworkPlayerId};
use crate::network::interpolation::NetworkInterpolationSet;
use crate::rendering::continuous_fov::VisibilityGeometry;
use crate::screens::settings_overlay;
use crate::systems::app_state::SharedOverlayState;
use crate::systems::match_setup::{
    HostRolePool,
    MatchPlayerSpec,
    PLAYER_SPAWN_ACTOR_SIZE,
};

const ROLE_SETTINGS_INTERACTABLE_ID: &str = "role_settings_terminal";
const ROLE_SETTINGS_INTERACTION_RANGE: f32 = 2.25;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LobbyAuthorityMode {
    Offline,
    NetworkHost,
    NetworkClient,
}

impl LobbyAuthorityMode {
    pub fn is_client(self) -> bool {
        matches!(self, Self::NetworkClient)
    }

    pub fn is_authoritative(self) -> bool {
        matches!(self, Self::Offline | Self::NetworkHost)
    }

    pub fn allows_local_match_start(self) -> bool {
        matches!(self, Self::Offline)
    }
}

#[derive(Debug, Clone)]
pub struct LobbyNetworkPlayerUiRecord {
    pub player_id: u64,
    pub display_name: String,
    pub is_host: bool,
}

#[derive(Debug, Clone)]
pub struct LobbyNetworkUiInfo {
    pub mode_label: String,
    pub room_code: Option<String>,
    pub local_network_player_id: Option<u64>,
    pub connected_players: Vec<LobbyNetworkPlayerUiRecord>,
    pub connection_status: Option<String>,
}

impl LobbyNetworkUiInfo {
    pub fn offline() -> Self {
        Self {
            mode_label: "Offline".to_string(),
            room_code: None,
            local_network_player_id: None,
            connected_players: Vec::new(),
            connection_status: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct LobbyPlayerState {
    pub entity_id: EntityId,
    pub network_player_id: NetworkPlayerId,
    pub network_entity_id: NetworkEntityId,
    pub name: String,
    pub is_local: bool,
    pub is_static_test_player: bool,
    pub is_ready: bool,
}

pub struct LobbySession {
    pub entity_manager: EntityManager,
    pub local_player_id: EntityId,
    pub network_entity_map: NetworkEntityMap,
    pub interpolation: NetworkInterpolationSet,
    pub players: Vec<LobbyPlayerState>,
    pub audio_events: Vec<AudioEvent>,
}

#[derive(Debug, Clone)]
pub enum LobbyOutcome {
    Continue,
    StartMatch(Vec<MatchPlayerSpec>),
    ReturnToMainMenu,
}

pub fn create_lobby_session(map_data: &MapData) -> LobbySession {
    create_offline_lobby_session(map_data)
}

pub fn create_offline_lobby_session(map_data: &MapData) -> LobbySession {
    let mut entity_manager = EntityManager::new();
    let mut network_entity_map = NetworkEntityMap::new();

    let lobby_specs = offline_lobby_player_specs();
    let spawn_points = lobby_spawn_points(map_data);

    let mut players = Vec::new();
    let mut local_player_id: Option<EntityId> = None;

    for (index, (name, is_local, is_static)) in lobby_specs.into_iter().enumerate() {
        let spawn = &spawn_points[index % spawn_points.len()];
        let (x, y) = spawn_center_to_actor_top_left(spawn);

        let entity_id = entity_manager.spawn_player(x, y, Role::robot());

        if let Some(player) = entity_manager.get_player_mut(entity_id) {
            player.name = name.to_string();
        }

        let network_id_value = (index + 1) as u64;
        let network_player_id = NetworkPlayerId::new(network_id_value);
        let network_entity_id = NetworkEntityId::new(network_id_value);

        network_entity_map
            .register_player_entity(network_player_id, network_entity_id, entity_id)
            .expect("Offline lobby network entity registration should not conflict");

        if is_local {
            local_player_id = Some(entity_id);
        }

        players.push(LobbyPlayerState {
            entity_id,
            network_player_id,
            network_entity_id,
            name: name.to_string(),
            is_local,
            is_static_test_player: is_static,
            is_ready: is_static,
        });
    }

    LobbySession {
        entity_manager,
        local_player_id: local_player_id.expect("Offline lobby must have one local player"),
        network_entity_map,
        interpolation: NetworkInterpolationSet::default(),
        players,
        audio_events: Vec::new(),
    }
}

pub fn create_network_host_lobby_session(map_data: &MapData) -> LobbySession {
    let mut entity_manager = EntityManager::new();
    let mut network_entity_map = NetworkEntityMap::new();

    let spawn_points = lobby_spawn_points(map_data);
    let spawn = &spawn_points[0 % spawn_points.len()];
    let (x, y) = spawn_center_to_actor_top_left(spawn);

    let entity_id = entity_manager.spawn_player(x, y, Role::robot());

    let network_player_id = NetworkPlayerId::HOST;
    let network_entity_id = NetworkEntityId::new(NetworkPlayerId::HOST.value());

    if let Some(player) = entity_manager.get_player_mut(entity_id) {
        player.name = "Local Host".to_string();
    }

    network_entity_map
        .register_player_entity(network_player_id, network_entity_id, entity_id)
        .expect("Network host lobby entity registration should not conflict");

    LobbySession {
        entity_manager,
        local_player_id: entity_id,
        network_entity_map,
        interpolation: NetworkInterpolationSet::default(),
        players: vec![LobbyPlayerState {
            entity_id,
            network_player_id,
            network_entity_id,
            name: "Local Host".to_string(),
            is_local: true,
            is_static_test_player: false,
            is_ready: false,
        }],
        audio_events: Vec::new(),
    }
}

pub fn create_network_client_lobby_session(map_data: &MapData) -> LobbySession {
    let mut entity_manager = EntityManager::new();
    let mut network_entity_map = NetworkEntityMap::new();

    let spawn_points = lobby_spawn_points(map_data);
    let spawn = &spawn_points[0 % spawn_points.len()];
    let (x, y) = spawn_center_to_actor_top_left(spawn);

    let placeholder_network_player_id = NetworkPlayerId::new(999_999);
    let placeholder_network_entity_id = NetworkEntityId::new(999_999);

    let entity_id = entity_manager.spawn_player(x, y, Role::robot());

    if let Some(player) = entity_manager.get_player_mut(entity_id) {
        player.name = "Connecting...".to_string();
    }

    network_entity_map
        .register_player_entity(
            placeholder_network_player_id,
            placeholder_network_entity_id,
            entity_id,
        )
        .expect("Network client placeholder registration should not conflict");

    LobbySession {
        entity_manager,
        local_player_id: entity_id,
        network_entity_map,
        interpolation: NetworkInterpolationSet::default(),
        players: vec![LobbyPlayerState {
            entity_id,
            network_player_id: placeholder_network_player_id,
            network_entity_id: placeholder_network_entity_id,
            name: "Connecting...".to_string(),
            is_local: true,
            is_static_test_player: false,
            is_ready: false,
        }],
        audio_events: Vec::new(),
    }
}

impl LobbySession {
    pub fn reset_after_match(&mut self, map_data: &MapData) {
        println!("[LOBBY] Resetting lobby after match");
        self.reset_for_lobby(map_data);
    }

    pub fn reset_for_lobby(&mut self, map_data: &MapData) {
        let spawn_points = lobby_spawn_points(map_data);

        for (index, lobby_player) in self.players.iter_mut().enumerate() {
            lobby_player.is_ready = lobby_player.is_static_test_player;

            let spawn = &spawn_points[index % spawn_points.len()];
            let (x, y) = spawn_center_to_actor_top_left(spawn);

            if let Some(player) = self.entity_manager.get_player_mut(lobby_player.entity_id) {
                player.actor.x = x;
                player.actor.y = y;
                player.life_state = crate::entities::life_state::LifeState::Alive;
            }
        }

        self.interpolation.clear();
        self.audio_events.clear();
    }

    pub fn player_count(&self) -> usize {
        self.players.len()
    }
}

pub fn ensure_network_lobby_player(
    session: &mut LobbySession,
    map_data: &MapData,
    network_player_id: NetworkPlayerId,
    display_name: String,
    is_local: bool,
    is_host: bool,
) -> EntityId {
    if let Some(existing_entity_id) = session
        .network_entity_map
        .local_entity_for_network_player(network_player_id)
    {
        if let Some(lobby_player) = session
            .players
            .iter_mut()
            .find(|player| player.network_player_id == network_player_id)
        {
            lobby_player.entity_id = existing_entity_id;
            lobby_player.name = display_name.clone();
            lobby_player.is_local = is_local;
        }

        if let Some(player) = session.entity_manager.get_player_mut(existing_entity_id) {
            player.name = display_name;
        }

        if is_local {
            session.local_player_id = existing_entity_id;
        }

        return existing_entity_id;
    }

    let spawn_points = lobby_spawn_points(map_data);
    let spawn_index = session.players.len() % spawn_points.len();
    let spawn = &spawn_points[spawn_index];
    let (x, y) = spawn_center_to_actor_top_left(spawn);

    let entity_id = session.entity_manager.spawn_player(x, y, Role::robot());

    if let Some(player) = session.entity_manager.get_player_mut(entity_id) {
        player.name = display_name.clone();
    }

    let network_entity_id = NetworkEntityId::new(network_player_id.value());

    session
        .network_entity_map
        .register_player_entity(network_player_id, network_entity_id, entity_id)
        .expect("Network lobby player registration should not conflict");

    session.players.push(LobbyPlayerState {
        entity_id,
        network_player_id,
        network_entity_id,
        name: display_name,
        is_local,
        is_static_test_player: false,
        is_ready: false,
    });

    if is_local {
        session.local_player_id = entity_id;
    }

    if is_host {
        if let Some(lobby_player) = session
            .players
            .iter_mut()
            .find(|player| player.network_player_id == network_player_id)
        {
            lobby_player.is_ready = false;
        }
    }

    entity_id
}

pub fn set_lobby_ready_for_network_player(
    session: &mut LobbySession,
    network_player_id: NetworkPlayerId,
    is_ready: bool,
) {
    if let Some(lobby_player) = session
        .players
        .iter_mut()
        .find(|player| player.network_player_id == network_player_id)
    {
        lobby_player.is_ready = is_ready;

        println!(
            "[LOBBY] Network player {} ready = {}",
            network_player_id.value(),
            is_ready
        );
    }
}

pub fn ready_state_for_network_player(
    session: &LobbySession,
    network_player_id: NetworkPlayerId,
) -> Option<bool> {
    session
        .players
        .iter()
        .find(|player| player.network_player_id == network_player_id)
        .map(|player| player.is_ready)
}

pub fn network_lobby_all_ready(session: &LobbySession) -> bool {
    !session.players.is_empty() && session.players.iter().all(|player| player.is_ready)
}

pub fn network_lobby_match_player_specs(session: &LobbySession) -> Vec<MatchPlayerSpec> {
    session
        .players
        .iter()
        .map(|player| MatchPlayerSpec {
            name: player.name.clone(),
            is_local: player.network_player_id == NetworkPlayerId::HOST,
            is_static_test_player: false,
        })
        .collect()
}

pub fn set_lobby_local_player_from_network_player_id(
    session: &mut LobbySession,
    network_player_id: NetworkPlayerId,
) -> bool {
    let Some(entity_id) = session
        .network_entity_map
        .local_entity_for_network_player(network_player_id)
    else {
        return false;
    };

    session.local_player_id = entity_id;

    for player in &mut session.players {
        player.is_local = player.network_player_id == network_player_id;
    }

    true
}

pub fn push_lobby_snapshot_interpolation_samples(
    session: &mut LobbySession,
    snapshot: &LobbySnapshotMessage,
    received_time_seconds: f32,
) {
    let active_entities: Vec<NetworkEntityId> = snapshot
        .players
        .iter()
        .map(|player| player.network_entity_id)
        .collect();

    for player in &snapshot.players {
        session.interpolation.push_sample(
            player.network_entity_id,
            snapshot.tick,
            received_time_seconds,
            player.x,
            player.y,
        );
    }

    session.interpolation.retain_entities(&active_entities);
}

pub fn apply_lobby_interpolated_transforms(
    session: &mut LobbySession,
    now_seconds: f32,
) {
    let player_records: Vec<(NetworkEntityId, EntityId)> = session
        .players
        .iter()
        .map(|player| (player.network_entity_id, player.entity_id))
        .collect();

    for (network_entity_id, local_entity_id) in player_records {
        let Some(transform) = session.interpolation.sample(network_entity_id, now_seconds) else {
            continue;
        };

        if let Some(player) = session.entity_manager.get_player_mut(local_entity_id) {
            player.actor.x = transform.x;
            player.actor.y = transform.y;
        }
    }
}

pub fn apply_lobby_input_to_network_player(
    session: &mut LobbySession,
    network_player_id: NetworkPlayerId,
    input: &InputStateMessage,
    grid: &GameGrid,
) -> bool {
    let Some(entity_id) = session
        .network_entity_map
        .local_entity_for_network_player(network_player_id)
    else {
        return false;
    };

    let Some(player) = session.entity_manager.get_player_mut(entity_id) else {
        return false;
    };

    let dt = input.dt_hint.clamp(0.0, 0.10);

    let mut dx = 0.0;
    let mut dy = 0.0;

    if input.up {
        dy += player.speed * dt;
    }

    if input.down {
        dy -= player.speed * dt;
    }

    if input.left {
        dx -= player.speed * dt;
    }

    if input.right {
        dx += player.speed * dt;
    }

    player.actor.apply_movement(dx, dy, grid);
    player.task_manager.update_navigation(player.x, player.y);

    true
}

pub fn update_and_render(
    session: &mut LobbySession,
    dt: f32,
    map_data: &MapData,
    grid: &GameGrid,
    visibility_geometry: &VisibilityGeometry,
    audio_engine: &mut Option<AudioEngine>,
    shared_overlay_state: &mut SharedOverlayState,
    host_role_pool: &mut HostRolePool,
    network_ui_info: &LobbyNetworkUiInfo,
    authority_mode: LobbyAuthorityMode,
) -> LobbyOutcome {
    if shared_overlay_state.is_open() {
        render_lobby_world(session, map_data, grid, visibility_geometry);
        render_lobby_hud(session, map_data, host_role_pool, network_ui_info, authority_mode);

        if shared_overlay_state.is_role_settings() {
            if authority_mode.is_client() {
                settings_overlay::update_and_render_role_settings_read_only(
                    shared_overlay_state,
                    host_role_pool,
                    session.player_count(),
                );
            } else {
                settings_overlay::update_and_render_role_settings(
                    shared_overlay_state,
                    host_role_pool,
                    session.player_count(),
                );
            }
        } else {
            settings_overlay::update_and_render(shared_overlay_state);
        }

        process_lobby_audio(session, audio_engine, grid);
        return LobbyOutcome::Continue;
    }

    if is_key_pressed(KeyCode::F10) {
        *shared_overlay_state = SharedOverlayState::Settings;
        return LobbyOutcome::Continue;
    }

    if is_key_pressed(KeyCode::Escape) {
        return LobbyOutcome::ReturnToMainMenu;
    }

    if authority_mode.is_authoritative() {
        if let Some(player) = session
            .entity_manager
            .local_player_mut(session.local_player_id)
        {
            player.update(dt, grid);
        }
    }

    let near_role_settings_terminal =
        role_settings_terminal_near_local_player(session, map_data);

    if authority_mode.is_authoritative()
        && near_role_settings_terminal
        && is_key_pressed(KeyCode::E)
    {
        *shared_overlay_state = SharedOverlayState::RoleSettings;
        return LobbyOutcome::Continue;
    }

    if authority_mode.is_authoritative() && is_key_pressed(KeyCode::R) {
        toggle_local_ready(session);
    }

    render_lobby_world(session, map_data, grid, visibility_geometry);
    render_lobby_hud(session, map_data, host_role_pool, network_ui_info, authority_mode);

    if authority_mode.is_authoritative() && near_role_settings_terminal {
        render_role_settings_prompt();
    }

    process_lobby_audio(session, audio_engine, grid);

    if authority_mode.allows_local_match_start() && all_ready(session) {
        let specs = to_match_player_specs(session);
        return LobbyOutcome::StartMatch(specs);
    }

    LobbyOutcome::Continue
}

fn offline_lobby_player_specs() -> Vec<(&'static str, bool, bool)> {
    vec![
        ("Local Host", true, false),
        ("Static Player 2", false, true),
        ("Static Player 3", false, true),
        ("Static Player 4", false, true),
    ]
}

fn lobby_spawn_points(map_data: &MapData) -> Vec<SpawnPoint> {
    let mut spawns: Vec<SpawnPoint> = map_data
        .spawn_points
        .iter()
        .filter(|spawn| spawn.group == "lobby")
        .cloned()
        .collect();

    if spawns.is_empty() {
        spawns = map_data.spawn_points.clone();
    }

    if spawns.is_empty() {
        spawns = fallback_lobby_spawns();
    }

    spawns
}

fn fallback_lobby_spawns() -> Vec<SpawnPoint> {
    vec![
        SpawnPoint {
            id: "fallback_lobby_spawn_1".to_string(),
            room: "Lobby".to_string(),
            group: "lobby".to_string(),
            x: 8.5,
            y: 8.5,
        },
        SpawnPoint {
            id: "fallback_lobby_spawn_2".to_string(),
            room: "Lobby".to_string(),
            group: "lobby".to_string(),
            x: 10.5,
            y: 8.5,
        },
        SpawnPoint {
            id: "fallback_lobby_spawn_3".to_string(),
            room: "Lobby".to_string(),
            group: "lobby".to_string(),
            x: 8.5,
            y: 10.5,
        },
        SpawnPoint {
            id: "fallback_lobby_spawn_4".to_string(),
            room: "Lobby".to_string(),
            group: "lobby".to_string(),
            x: 10.5,
            y: 10.5,
        },
    ]
}

fn spawn_center_to_actor_top_left(spawn: &SpawnPoint) -> (f32, f32) {
    (
        spawn.x - PLAYER_SPAWN_ACTOR_SIZE * 0.5,
        spawn.y - PLAYER_SPAWN_ACTOR_SIZE * 0.5,
    )
}

fn toggle_local_ready(session: &mut LobbySession) {
    if let Some(local) = session.players.iter_mut().find(|p| p.is_local) {
        local.is_ready = !local.is_ready;

        println!(
            "[LOBBY] Local ready toggled: {}",
            if local.is_ready { "READY" } else { "NOT READY" }
        );
    }
}

fn all_ready(session: &LobbySession) -> bool {
    !session.players.is_empty() && session.players.iter().all(|p| p.is_ready)
}

fn to_match_player_specs(session: &LobbySession) -> Vec<MatchPlayerSpec> {
    session
        .players
        .iter()
        .map(|player| MatchPlayerSpec {
            name: player.name.clone(),
            is_local: player.is_local,
            is_static_test_player: player.is_static_test_player,
        })
        .collect()
}

fn role_settings_terminal_near_local_player(
    session: &LobbySession,
    map_data: &MapData,
) -> bool {
    let terminal = role_settings_interactable(map_data);

    let Some(terminal) = terminal else {
        return false;
    };

    let Some(local_player) = session.entity_manager.local_player(session.local_player_id) else {
        return false;
    };

    let (px, py) = local_player.audio_position();
    let terminal_x = terminal.x + terminal.width * 0.5;
    let terminal_y = terminal.y + terminal.height * 0.5;

    let dx = terminal_x - px;
    let dy = terminal_y - py;

    (dx * dx + dy * dy).sqrt() <= ROLE_SETTINGS_INTERACTION_RANGE
}

fn role_settings_interactable(map_data: &MapData) -> Option<&Interactable> {
    map_data
        .interactables
        .iter()
        .find(|interactable| {
            interactable.id == ROLE_SETTINGS_INTERACTABLE_ID
                || interactable.int_type == "RoleSettings"
        })
}

fn render_lobby_world(
    session: &LobbySession,
    map_data: &MapData,
    grid: &GameGrid,
    visibility_geometry: &VisibilityGeometry,
) {
    crate::rendering::camera::setup_camera(
        &session.entity_manager,
        session.local_player_id,
        map_data,
    );

    crate::rendering::draw::render_frame(
        map_data,
        &session.entity_manager,
        session.local_player_id,
        grid,
        visibility_geometry,
    );
}

fn render_lobby_hud(
    session: &LobbySession,
    map_data: &MapData,
    host_role_pool: &HostRolePool,
    network_ui_info: &LobbyNetworkUiInfo,
    authority_mode: LobbyAuthorityMode,
) {
    set_default_camera();

    let pad = 20.0;

    draw_rectangle(
        0.0,
        0.0,
        450.0,
        346.0,
        Color::new(0.0, 0.0, 0.0, 0.45),
    );

    draw_text("LOBBY", pad, 34.0, 32.0, WHITE);

    let ready_instruction = if authority_mode.is_client() {
        "R: Send Ready / Unready"
    } else {
        "R: Ready / Unready"
    };

    draw_text(ready_instruction, pad, 68.0, 20.0, LIGHTGRAY);

    if authority_mode.is_client() {
        draw_text("Movement is host-authoritative", pad, 94.0, 20.0, LIGHTGRAY);
    } else {
        draw_text("E: Use role terminal", pad, 94.0, 20.0, LIGHTGRAY);
    }

    draw_text("ESC: Main Menu", pad, 120.0, 20.0, LIGHTGRAY);
    draw_text("F10: Settings", pad, 146.0, 20.0, LIGHTGRAY);

    let ready_count = session.players.iter().filter(|p| p.is_ready).count();
    let total = session.players.len();
    let ready_text = format!("Ready: {}/{}", ready_count, total);

    draw_text(&ready_text, pad, 182.0, 24.0, YELLOW);

    let role_text = format!(
        "Threats next match: {}",
        host_role_pool.threat_count
    );

    draw_text(&role_text, pad, 210.0, 20.0, ORANGE);

    render_network_status_panel(network_ui_info, pad, 244.0);

    let mut y = 34.0;
    let panel_x = screen_width() - 350.0;

    draw_rectangle(
        panel_x - 15.0,
        0.0,
        365.0,
        90.0 + session.players.len() as f32 * 28.0
            + network_ui_info.connected_players.len() as f32 * 24.0,
        Color::new(0.0, 0.0, 0.0, 0.45),
    );

    draw_text("LOBBY PLAYERS", panel_x, y, 24.0, WHITE);
    y += 34.0;

    for player in &session.players {
        let status = if player.is_ready { "READY" } else { "WAITING" };
        let color = if player.is_ready { GREEN } else { ORANGE };
        let local_marker = if player.is_local { " (You)" } else { "" };
        let line = format!(
            "#{} {}{} - {}",
            player.network_player_id.value(),
            player.name,
            local_marker,
            status
        );

        draw_text(&line, panel_x, y, 19.0, color);
        y += 28.0;
    }

    y += 10.0;
    draw_text("NETWORK PLAYERS", panel_x, y, 22.0, SKYBLUE);
    y += 28.0;

    if network_ui_info.connected_players.is_empty() {
        draw_text("None", panel_x, y, 18.0, DARKGRAY);
        y += 24.0;
    } else {
        for player in &network_ui_info.connected_players {
            let host_marker = if player.is_host { " host" } else { "" };
            let line = format!(
                "#{} {}{}",
                player.player_id,
                player.display_name,
                host_marker
            );

            draw_text(&line, panel_x, y, 18.0, LIGHTGRAY);
            y += 24.0;
        }
    }

    if role_settings_interactable(map_data).is_none() {
        draw_text(
            "No role terminal found in lobby map",
            panel_x,
            y + 8.0,
            16.0,
            RED,
        );
    }
}

fn render_network_status_panel(
    network_ui_info: &LobbyNetworkUiInfo,
    x: f32,
    y: f32,
) {
    let mode_line = format!("Network Mode: {}", network_ui_info.mode_label);
    draw_text(&mode_line, x, y, 18.0, SKYBLUE);

    let room_line = match &network_ui_info.room_code {
        Some(room_code) => format!("Room Code: {}", room_code),
        None => "Room Code: -".to_string(),
    };

    draw_text(&room_line, x, y + 22.0, 18.0, LIGHTGRAY);

    let local_line = match network_ui_info.local_network_player_id {
        Some(player_id) => format!("Your NetworkPlayerId: {}", player_id),
        None => "Your NetworkPlayerId: pending".to_string(),
    };

    draw_text(&local_line, x, y + 44.0, 18.0, LIGHTGRAY);

    if let Some(status) = &network_ui_info.connection_status {
        draw_text(status, x, y + 66.0, 16.0, GRAY);
    }
}

fn render_role_settings_prompt() {
    set_default_camera();

    let prompt_w = 330.0;
    let prompt_h = 52.0;
    let padding = 20.0;

    let box_x = screen_width() - prompt_w - padding;
    let box_y = screen_height() - prompt_h - padding;

    draw_rectangle(
        box_x,
        box_y,
        prompt_w,
        prompt_h,
        Color::new(0.1, 0.1, 0.1, 0.82),
    );

    draw_rectangle_lines(box_x, box_y, prompt_w, prompt_h, 2.0, YELLOW);

    draw_text(
        "Press [E] for Role Settings",
        box_x + 15.0,
        box_y + 33.0,
        22.0,
        WHITE,
    );
}

fn process_lobby_audio(
    session: &mut LobbySession,
    audio_engine: &mut Option<AudioEngine>,
    grid: &GameGrid,
) {
    let (listener_x, listener_y) = session
        .entity_manager
        .local_player(session.local_player_id)
        .map(|p| p.audio_position())
        .unwrap_or((0.0, 0.0));
    if let Some(audio_engine) = audio_engine.as_mut() {
        crate::audio::process_audio_events(
            &mut session.audio_events,
            audio_engine,
            listener_x,
            listener_y,
            grid,
        );
    } else {
        session.audio_events.clear();
    }
}
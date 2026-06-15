use macroquad::prelude::*;
use std::{env, fs};
use std::net::SocketAddr;

mod map;
mod entities;
mod rendering;
mod ui;
mod systems;
mod tasks;
mod audio;
mod geometry;
mod screens;
mod network;

use audio::voice_io::{
    VoiceCaptureDebugState,
    VoiceDebugFrameReport,
    VoiceOpenMicDebugSummary,
};
use map::grid::GameGrid;
use map::loader::MapData;
use network::dto::{ReturnToLobbyReasonDto, RoomCode};
use network::game_flow::{
    build_lobby_network_ui_info,
    GameNetwork,
};
use network::runtime::NetworkRuntime;
use network::udp_transport::DEV_ROOM_CODE;
use screens::in_match::{
    apply_match_interpolated_transforms,
    create_match_session_from_specs,
    update_and_render as update_in_match,
    InMatchOutcome,
    MatchAuthorityMode,
    MatchSession,
};
use screens::lobby::{
    apply_lobby_interpolated_transforms,
    create_network_client_lobby_session,
    create_network_host_lobby_session,
    create_offline_lobby_session,
    update_and_render as update_lobby,
    LobbyAuthorityMode,
    LobbyOutcome,
    LobbySession,
};
use screens::main_menu::{
    update_and_render as update_main_menu,
    MainMenuOutcome,
    MainMenuState,
};
use systems::app_state::{AppState, SharedOverlayState};
use systems::match_setup::{
    HostRolePool,
    MatchSetupConfig,
    RoleDebugOverride,
};
use systems::victory::VictoryConfig;
use ui::text_cache::UiTextCache;

const VICTORY_CONFIG: VictoryConfig = VictoryConfig {
    task_lists_required: 10,
};

const RENDEZVOUS_ADDR_ENV: &str = "WE_ROBOTS_RENDEZVOUS_ADDR";
const INTERNET_ROOM_CODE_LEN: usize = 6;
const INTERNET_ROOM_CODE_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

fn window_conf() -> Conf {
    Conf {
        window_title: "We, Robots - MVP".to_owned(),
        window_width: 1024,
        window_height: 768,
        ..Default::default()
    }
}

fn load_map(path: &str) -> MapData {
    let map_json = fs::read_to_string(path)
        .unwrap_or_else(|_| panic!("Failed to read map file: {}", path));
    serde_json::from_str(&map_json)
        .unwrap_or_else(|_| panic!("Failed to parse map JSON structure: {}", path))
}

fn build_match_setup_config(host_role_pool: &HostRolePool) -> MatchSetupConfig {
    MatchSetupConfig {
        host_role_pool: host_role_pool.clone(),
        debug_override: RoleDebugOverride::None,
    }
}

fn lobby_authority_mode_from_runtime(network_runtime: &NetworkRuntime) -> LobbyAuthorityMode {
    match network_runtime {
        NetworkRuntime::Offline(_) => LobbyAuthorityMode::Offline,
        NetworkRuntime::Host(_) => LobbyAuthorityMode::NetworkHost,
        NetworkRuntime::Client(_) => LobbyAuthorityMode::NetworkClient,
    }
}

fn match_authority_mode_from_runtime(network_runtime: &NetworkRuntime) -> MatchAuthorityMode {
    match network_runtime {
        NetworkRuntime::Offline(_) => MatchAuthorityMode::Offline,
        NetworkRuntime::Host(_) => MatchAuthorityMode::NetworkHost,
        NetworkRuntime::Client(_) => MatchAuthorityMode::NetworkClient,
    }
}

fn create_lobby_for_runtime(
    network_runtime: &NetworkRuntime,
    lobby_map_data: &MapData,
) -> LobbySession {
    match network_runtime {
        NetworkRuntime::Offline(_) => create_offline_lobby_session(lobby_map_data),
        NetworkRuntime::Host(_) => create_network_host_lobby_session(lobby_map_data),
        NetworkRuntime::Client(_) => create_network_client_lobby_session(lobby_map_data),
    }
}

fn configured_rendezvous_addr() -> Result<Option<SocketAddr>, String> {
    let Ok(raw_value) = env::var(RENDEZVOUS_ADDR_ENV) else {
        return Ok(None);
    };

    let trimmed = raw_value.trim();

    if trimmed.is_empty() {
        return Ok(None);
    }

    trimmed
        .parse::<SocketAddr>()
        .map(Some)
        .map_err(|_| {
            format!(
                "Invalid {} value '{}'. Expected host:port, for example 127.0.0.1:40000.",
                RENDEZVOUS_ADDR_ENV,
                trimmed
            )
        })
}

fn generate_internet_room_code() -> String {
    let mut room_code = String::with_capacity(INTERNET_ROOM_CODE_LEN);

    for _ in 0..INTERNET_ROOM_CODE_LEN {
        let index = macroquad::rand::gen_range(
            0,
            INTERNET_ROOM_CODE_ALPHABET.len() as i32,
        ) as usize;

        room_code.push(INTERNET_ROOM_CODE_ALPHABET[index] as char);
    }

    room_code
}

fn generate_rendezvous_nonce(now_seconds: f32) -> u64 {
    let high = macroquad::rand::gen_range(0, i32::MAX) as u64;
    let low = macroquad::rand::gen_range(0, i32::MAX) as u64;
    let time_bits = now_seconds.to_bits() as u64;

    (high << 32) ^ low ^ time_bits
}

fn drain_and_log_open_mic_capture(
    voice_capture_debug_state: &mut VoiceCaptureDebugState,
    context_label: &str,
    open_mic_capture_announced: &mut bool,
) -> Vec<VoiceDebugFrameReport> {
    if !*open_mic_capture_announced {
        println!(
            "[VOICE AUDIO] Open mic capture requested for context={}",
            context_label
        );
        *open_mic_capture_announced = true;
    }

    match voice_capture_debug_state.drain_open_mic_frames() {
        Ok(frames) => {
            let Some(summary) = VoiceOpenMicDebugSummary::from_reports(context_label, &frames)
            else {
                return frames;
            };

            if summary.has_voice_activity() {
                println!(
                    "[VOICE AUDIO] Open mic context={} frames={} active={} first_rms={:.4} first_peak={:.4} samples={} payload_bytes={}",
                    summary.context_label,
                    summary.frame_count,
                    summary.active_frame_count,
                    summary.first_active_rms.unwrap_or(0.0),
                    summary.first_active_peak.unwrap_or(0.0),
                    summary.frame_sample_count.unwrap_or(0),
                    summary.payload_len.unwrap_or(0)
                );
            }

            frames
        }
        Err(error) => {
            println!(
                "[VOICE AUDIO] Failed to drain open mic frames context={}: {}",
                context_label,
                error
            );

            Vec::new()
        }
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    macroquad::rand::srand(macroquad::miniquad::date::now() as _);

    let lobby_map_data = load_map("maps/lobby.json");
    let match_map_data = load_map("maps/cluedo_mansion.json");

    let lobby_grid = GameGrid::new(&lobby_map_data);
    let match_grid = GameGrid::new(&match_map_data);

    let lobby_visibility_geometry =
        rendering::continuous_fov::build_visibility_geometry(&lobby_grid);
    let match_visibility_geometry =
        rendering::continuous_fov::build_visibility_geometry(&match_grid);

    let mut audio_engine = match audio::engine::AudioEngine::start_default_output() {
        Ok(engine) => Some(engine),
        Err(error) => {
            println!("[AUDIO ENGINE] Failed to start CPAL output: {}", error);
            println!("[AUDIO ENGINE] Continuing without audio output");
            None
        }
    };

    let mut voice_capture_debug_state = VoiceCaptureDebugState::new();
    let mut open_mic_capture_announced = false;

    let mut host_role_pool = HostRolePool::mvp_default();
    let mut network_runtime = NetworkRuntime::offline();
    let mut game_network = GameNetwork::new();

    let mut app_state = AppState::MainMenu;
    let mut shared_overlay_state = SharedOverlayState::None;
    let mut main_menu_state = MainMenuState::new();
    let mut lobby_session: Option<LobbySession> = None;
    let mut match_session: Option<MatchSession> = None;
    let mut ui_text_cache = UiTextCache::new();

    loop {
        let dt = get_frame_time();
        let now_seconds = get_time() as f32;

        ui_text_cache.update();

        let open_mic_frames = match app_state {
            AppState::MainMenu => {
                voice_capture_debug_state.update_f2_debug();
                Vec::new()
            }
            AppState::Lobby => drain_and_log_open_mic_capture(
                &mut voice_capture_debug_state,
                "lobby",
                &mut open_mic_capture_announced,
            ),
            AppState::InMatch => drain_and_log_open_mic_capture(
                &mut voice_capture_debug_state,
                "match",
                &mut open_mic_capture_announced,
            ),
        };

        let client_pump_outcome = game_network.pump(
            &mut network_runtime,
            &mut main_menu_state,
            &mut lobby_session,
            &mut match_session,
            &lobby_map_data,
            &match_map_data,
            &lobby_grid,
            &match_grid,
            &match_visibility_geometry,
            &mut host_role_pool,
            VICTORY_CONFIG,
            now_seconds,
        );

        game_network.drain_voice_playback_to_audio_engine(
            audio_engine.as_mut(),
            now_seconds,
        );

        if client_pump_outcome.joined_lobby && matches!(app_state, AppState::MainMenu) {
            println!("[NETWORK] Client JoinAccepted received — entering network client lobby");

            if lobby_session.is_none() {
                lobby_session = Some(create_network_client_lobby_session(&lobby_map_data));
            }

            shared_overlay_state = SharedOverlayState::None;
            app_state = AppState::Lobby;
            ui_text_cache.request_refresh();
        }

        if client_pump_outcome.returned_to_lobby {
            println!("[NETWORK] Return-to-lobby correction/event received — entering lobby");

            match_session = None;

            if lobby_session.is_none() {
                lobby_session = Some(create_lobby_for_runtime(
                    &network_runtime,
                    &lobby_map_data,
                ));
            }

            shared_overlay_state = SharedOverlayState::None;
            app_state = AppState::Lobby;
            ui_text_cache.request_refresh();
        }

        if client_pump_outcome.started_match {
            println!("[NETWORK] Client StartMatch received — entering match");

            shared_overlay_state = SharedOverlayState::None;
            app_state = AppState::InMatch;
            ui_text_cache.request_refresh();
        }

        match app_state {
            AppState::MainMenu => {
                match update_main_menu(
                    &mut shared_overlay_state,
                    &mut main_menu_state,
                ) {
                    MainMenuOutcome::Continue => {}
                    MainMenuOutcome::HostGame => {
                        println!("[NETWORK] Host Game selected");

                        let rendezvous_addr = match configured_rendezvous_addr() {
                            Ok(value) => value,
                            Err(error) => {
                                println!("[NETWORK] {}", error);
                                main_menu_state.set_status_message(error);
                                ui_text_cache.request_refresh();
                                continue;
                            }
                        };

                        network_runtime = NetworkRuntime::new_host("Local Host");

                        if let Some(rendezvous_addr) = rendezvous_addr {
                            let room_code = generate_internet_room_code();
                            let host_nonce = generate_rendezvous_nonce(now_seconds);

                            if let NetworkRuntime::Host(host_runtime) = &mut network_runtime {
                                host_runtime.set_room_code(RoomCode::new(room_code.clone()));
                            }

                            match game_network.start_internet_host_with_rendezvous(
                                rendezvous_addr,
                                &room_code,
                                host_nonce,
                                now_seconds,
                            ) {
                                Ok(()) => {
                                    println!(
                                        "[NETWORK] Internet UDP host started. Room code: {} rendezvous={} host_nonce={}",
                                        room_code,
                                        rendezvous_addr,
                                        host_nonce
                                    );
                                    main_menu_state.set_status_message(format!(
                                        "Internet room {} registering with rendezvous...",
                                        room_code
                                    ));
                                }
                                Err(error) => {
                                    println!(
                                        "[NETWORK] Failed to start internet UDP host: {:?}",
                                        error
                                    );
                                    network_runtime = NetworkRuntime::offline();
                                    game_network.reset();
                                    main_menu_state.set_status_message(
                                        "Failed to start internet UDP host. See console for details.",
                                    );
                                    ui_text_cache.request_refresh();
                                    next_frame().await;
                                    continue;
                                }
                            }
                        } else {
                            if let NetworkRuntime::Host(host_runtime) = &mut network_runtime {
                                host_runtime.set_room_code(RoomCode::new(DEV_ROOM_CODE));
                            }

                            match game_network.start_dev_host() {
                                Ok(()) => {
                                    println!(
                                        "[NETWORK] UDP host started. Dev room code: {}",
                                        DEV_ROOM_CODE
                                    );
                                    main_menu_state.clear_status_message();
                                }
                                Err(error) => {
                                    println!("[NETWORK] Failed to start UDP host: {:?}", error);
                                    network_runtime = NetworkRuntime::offline();
                                    game_network.reset();
                                    main_menu_state.set_status_message(
                                        "Failed to start localhost UDP host. Is another instance already hosting?",
                                    );
                                    ui_text_cache.request_refresh();
                                    next_frame().await;
                                    continue;
                                }
                            }
                        }

                        lobby_session = Some(create_network_host_lobby_session(&lobby_map_data));
                        match_session = None;
                        shared_overlay_state = SharedOverlayState::None;
                        app_state = AppState::Lobby;
                        ui_text_cache.request_refresh();
                    }
                    MainMenuOutcome::JoinGame { room_code } => {
                        let normalized_room_code = room_code.trim().to_ascii_uppercase();

                        println!(
                            "[NETWORK] Join Game selected with room code '{}'",
                            normalized_room_code
                        );

                        let rendezvous_addr = match configured_rendezvous_addr() {
                            Ok(value) => value,
                            Err(error) => {
                                println!("[NETWORK] {}", error);
                                main_menu_state.set_status_message(error);
                                ui_text_cache.request_refresh();
                                continue;
                            }
                        };

                        if let Some(rendezvous_addr) = rendezvous_addr {
                            let client_nonce = generate_rendezvous_nonce(now_seconds);

                            network_runtime =
                                NetworkRuntime::new_client(RoomCode::new(normalized_room_code.clone()));
                            lobby_session = Some(create_network_client_lobby_session(&lobby_map_data));
                            match_session = None;

                            match game_network.start_internet_client_with_rendezvous(
                                &mut network_runtime,
                                rendezvous_addr,
                                &normalized_room_code,
                                client_nonce,
                                "Client Player",
                                now_seconds,
                            ) {
                                Ok(()) => {
                                    println!(
                                        "[NETWORK] Internet UDP client started. Resolving room {} via rendezvous={} client_nonce={}",
                                        normalized_room_code,
                                        rendezvous_addr,
                                        client_nonce
                                    );

                                    main_menu_state.set_status_message(format!(
                                        "Resolving room {} via rendezvous...",
                                        normalized_room_code
                                    ));

                                    shared_overlay_state = SharedOverlayState::None;
                                    app_state = AppState::Lobby;
                                    ui_text_cache.request_refresh();
                                    continue;
                                }
                                Err(error) => {
                                    println!(
                                        "[NETWORK] Failed to start internet UDP client: {:?}",
                                        error
                                    );

                                    network_runtime = NetworkRuntime::offline();
                                    game_network.reset();
                                    lobby_session = None;
                                    match_session = None;

                                    main_menu_state.set_status_message(
                                        "Failed to start internet UDP client. See console for details.",
                                    );

                                    shared_overlay_state = SharedOverlayState::None;
                                    ui_text_cache.request_refresh();
                                    continue;
                                }
                            }
                        }

                        if normalized_room_code != DEV_ROOM_CODE {
                            main_menu_state.set_status_message(format!(
                                "For localhost testing, use code {}. For internet rooms, set WE_ROBOTS_RENDEZVOUS_ADDR.",
                                DEV_ROOM_CODE
                            ));
                            ui_text_cache.request_refresh();
                            continue;
                        }

                        network_runtime =
                            NetworkRuntime::new_client(RoomCode::new(normalized_room_code.clone()));
                        lobby_session = Some(create_network_client_lobby_session(&lobby_map_data));
                        match_session = None;

                        match game_network.start_dev_client_and_send_join(
                            &mut network_runtime,
                            "Client Player",
                        ) {
                            Ok(()) => {
                                println!("[NETWORK] UDP client started");
                                main_menu_state.set_status_message(format!(
                                    "Joining {} over localhost UDP...",
                                    normalized_room_code
                                ));
                            }
                            Err(error) => {
                                println!("[NETWORK] Failed to start UDP client: {:?}", error);
                                network_runtime = NetworkRuntime::offline();
                                game_network.reset();
                                main_menu_state.set_status_message(
                                    "Failed to start localhost UDP client.",
                                );
                            }
                        }

                        shared_overlay_state = SharedOverlayState::None;
                        ui_text_cache.request_refresh();
                    }
                }
            }
            AppState::Lobby => {
                if lobby_session.is_none() {
                    lobby_session = Some(create_lobby_for_runtime(
                        &network_runtime,
                        &lobby_map_data,
                    ));
                    ui_text_cache.request_refresh();
                }

                game_network.send_client_lobby_messages_if_needed(
                    dt,
                    &mut network_runtime,
                    lobby_session.as_ref(),
                );

                game_network.send_client_live_voice_frames_if_needed(
                    &mut network_runtime,
                    &open_mic_frames,
                    "lobby",
                );

                game_network.send_host_live_voice_frames_if_needed(
                    &mut network_runtime,
                    lobby_session.as_ref(),
                    match_session.as_ref(),
                    &lobby_grid,
                    &match_grid,
                    &open_mic_frames,
                    "lobby",
                    now_seconds,
                );

                if matches!(&network_runtime, NetworkRuntime::Client(_)) {
                    if let Some(session) = lobby_session.as_mut() {
                        apply_lobby_interpolated_transforms(session, now_seconds);
                    }
                }

                let network_ui_info = build_lobby_network_ui_info(&network_runtime);
                let lobby_authority_mode = lobby_authority_mode_from_runtime(&network_runtime);

                let outcome = {
                    let session = lobby_session
                        .as_mut()
                        .expect("LobbySession should exist while AppState::Lobby");

                    update_lobby(
                        session,
                        dt,
                        &lobby_map_data,
                        &lobby_grid,
                        &lobby_visibility_geometry,
                        &mut audio_engine,
                        &mut shared_overlay_state,
                        &mut host_role_pool,
                        &network_ui_info,
                        lobby_authority_mode,
                    )
                };

                if game_network.maybe_start_network_match(
                    &mut network_runtime,
                    lobby_session.as_ref(),
                    &mut match_session,
                    &match_map_data,
                    &host_role_pool,
                    now_seconds,
                ) {
                    shared_overlay_state = SharedOverlayState::None;
                    app_state = AppState::InMatch;
                    ui_text_cache.request_refresh();
                    next_frame().await;
                    continue;
                }

                game_network.broadcast_lobby_snapshots_if_due(
                    dt,
                    &mut network_runtime,
                    lobby_session.as_ref(),
                    &host_role_pool,
                );

                match outcome {
                    LobbyOutcome::Continue => {}
                    LobbyOutcome::ReturnToMainMenu => {
                        println!("[NETWORK] Returning to Main Menu");

                        network_runtime = NetworkRuntime::offline();
                        game_network.reset();
                        match_session = None;
                        shared_overlay_state = SharedOverlayState::None;
                        app_state = AppState::MainMenu;
                        ui_text_cache.request_refresh();
                    }
                    LobbyOutcome::StartMatch(player_specs) => {
                        let match_setup_config =
                            build_match_setup_config(&host_role_pool);

                        match_session = Some(create_match_session_from_specs(
                            &match_map_data,
                            &match_setup_config,
                            &player_specs,
                        ));

                        shared_overlay_state = SharedOverlayState::None;
                        app_state = AppState::InMatch;
                        ui_text_cache.request_refresh();
                    }
                }
            }
            AppState::InMatch => {
                if match_session.is_none() {
                    let fallback_specs =
                        systems::match_setup::default_direct_match_player_specs();
                    let match_setup_config =
                        build_match_setup_config(&host_role_pool);

                    match_session = Some(create_match_session_from_specs(
                        &match_map_data,
                        &match_setup_config,
                        &fallback_specs,
                    ));

                    ui_text_cache.request_refresh();
                }

                game_network.send_client_match_messages_if_needed(
                    dt,
                    &mut network_runtime,
                    match_session.as_mut(),
                );

                game_network.send_client_live_voice_frames_if_needed(
                    &mut network_runtime,
                    &open_mic_frames,
                    "match",
                );

                game_network.send_host_live_voice_frames_if_needed(
                    &mut network_runtime,
                    lobby_session.as_ref(),
                    match_session.as_ref(),
                    &lobby_grid,
                    &match_grid,
                    &open_mic_frames,
                    "match",
                    now_seconds,
                );

                if matches!(&network_runtime, NetworkRuntime::Client(_)) {
                    if let Some(session) = match_session.as_mut() {
                        apply_match_interpolated_transforms(session, now_seconds);
                    }
                }

                let match_authority_mode = match_authority_mode_from_runtime(&network_runtime);

                let outcome = {
                    let session = match_session
                        .as_mut()
                        .expect("MatchSession should exist while AppState::InMatch");

                    update_in_match(
                        session,
                        dt,
                        &match_map_data,
                        &match_grid,
                        &match_visibility_geometry,
                        &mut audio_engine,
                        VICTORY_CONFIG,
                        &mut shared_overlay_state,
                        match_authority_mode,
                    )
                };

                game_network.broadcast_match_snapshots_if_due(
                    dt,
                    &mut network_runtime,
                    match_session.as_ref(),
                );

                match outcome {
                    InMatchOutcome::Continue => {}
                    InMatchOutcome::ReturnToLobby => {
                        if matches!(network_runtime, NetworkRuntime::Host(_)) {
                            game_network.broadcast_return_to_lobby(
                                &network_runtime,
                                ReturnToLobbyReasonDto::MatchEnded,
                                now_seconds,
                            );
                        }

                        match_session = None;
                        game_network.reset_match_start_guard();

                        if lobby_session.is_none() {
                            lobby_session = Some(create_lobby_for_runtime(
                                &network_runtime,
                                &lobby_map_data,
                            ));
                        }

                        if let Some(session) = lobby_session.as_mut() {
                            session.reset_after_match(&lobby_map_data);
                        }

                        shared_overlay_state = SharedOverlayState::None;
                        app_state = AppState::Lobby;
                        ui_text_cache.request_refresh();
                    }
                }
            }
        }

        next_frame().await;
    }
}
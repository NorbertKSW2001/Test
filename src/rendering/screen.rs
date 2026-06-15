use macroquad::prelude::*;

use crate::entities::entity_manager::EntityManager;
use crate::entities::id::EntityId;
use crate::map::grid::GameGrid;
use crate::map::loader::MapData;
use crate::rendering::continuous_fov::VisibilityGeometry;
use crate::systems::app_state::{MeetingPhase, OverlayState};
use crate::tasks::activity::ActiveActivity;

pub fn render_gameplay_screen(
    map_data: &MapData,
    entity_manager: &mut EntityManager,
    local_player_id: EntityId,
    grid: &GameGrid,
    visibility_geometry: &VisibilityGeometry,
    overlay_state: &OverlayState,
    active_activity: &mut Option<ActiveActivity>,
) {
    crate::rendering::camera::setup_camera(
        entity_manager,
        local_player_id,
        map_data,
    );

    crate::rendering::draw::render_frame(
        map_data,
        entity_manager,
        local_player_id,
        grid,
        visibility_geometry,
    );

    if matches!(overlay_state, OverlayState::None) {
        if let Some(player) = entity_manager.local_player_mut(local_player_id) {
            crate::systems::navigation::update_navigation_cache(
                player.x,
                player.y,
                &mut player.task_manager,
                &map_data.interactables,
                grid,
            );

            crate::systems::navigation::update_compass(
                player.x,
                player.y,
                &mut player.task_manager,
            );
        }
    }

    if let Some(player) = entity_manager.local_player_mut(local_player_id) {
        crate::ui::hud::render_task_list(&mut player.task_manager);
    }

    if matches!(overlay_state, OverlayState::None) {
        if let Some(player) = entity_manager.local_player(local_player_id) {
            crate::ui::hud::render_player_info(player);

            let slots =
                crate::systems::interaction_discovery::populate_interaction_slots_continuous(
                    player,
                    entity_manager,
                    &map_data.interactables,
                    grid,
                    visibility_geometry,
                    &player.task_manager,
                );

            crate::ui::hud::render_interaction_slots_hud(&slots);
        }
    }

    if matches!(overlay_state, OverlayState::Activity) {
        if let Some(activity) = active_activity {
            activity.draw();
        }
    }
}

pub fn render_body_reported_screen(
    map_data: &MapData,
    entity_manager: &EntityManager,
    local_player_id: EntityId,
    grid: &GameGrid,
    visibility_geometry: &VisibilityGeometry,
    timer_remaining: f32,
) {
    crate::rendering::camera::setup_camera(
        entity_manager,
        local_player_id,
        map_data,
    );

    crate::rendering::draw::render_frame(
        map_data,
        entity_manager,
        local_player_id,
        grid,
        visibility_geometry,
    );

    if let Some(player) = entity_manager.local_player(local_player_id) {
        crate::ui::hud::render_player_info(player);

        let slots =
            crate::systems::interaction_discovery::populate_interaction_slots_continuous(
                player,
                entity_manager,
                &map_data.interactables,
                grid,
                visibility_geometry,
                &player.task_manager,
            );

        crate::ui::hud::render_interaction_slots_hud(&slots);
    }

    crate::ui::splash::render_body_reported_overlay(timer_remaining);
}

pub fn render_meeting_screen(
    timer_remaining: f32,
    entity_manager: &EntityManager,
    local_player_id: EntityId,
    selected_vote: &mut Option<crate::entities::vote_target::VoteTarget>,
    phase: MeetingPhase,
    vote_tally: &Option<crate::entities::vote_tally::VoteTally>,
) {
    let local_can_vote = entity_manager
        .local_player(local_player_id)
        .map(crate::ui::meeting::vote_eligible)
        .unwrap_or(false);

    if !local_can_vote {
        *selected_vote = None;
    }

    let mut sorted_players: Vec<&crate::entities::player::Player> =
        entity_manager.players().collect();

    sorted_players.sort_by(|a, b| {
        a.actor.entity_id.cmp(&b.actor.entity_id)
    });

    let screen_w = screen_width();
    let screen_h = screen_height();

    let top_h = screen_h * 0.35;
    let bottom_y = top_h;
    let bottom_h = screen_h - top_h;

    let right_w = screen_w * 2.0 / 3.0;
    let right_x = screen_w / 3.0;

    let card_layouts = crate::ui::meeting::compute_player_grid_layout(
        right_x,
        bottom_y,
        right_w,
        bottom_h,
        &sorted_players,
    );

    let (mouse_x_val, mouse_y_val) = mouse_position();
    let mouse_pos = vec2(mouse_x_val, mouse_y_val);

    let mouse_clicked =
        local_can_vote
            && matches!(phase, MeetingPhase::Discussion)
            && is_mouse_button_pressed(MouseButton::Left);

    let mut pending_selection = *selected_vote;

    if mouse_clicked {
        let mut click_consumed = false;

        for layout in &card_layouts {
            if let Some(player) = sorted_players
                .iter()
                .find(|p| p.actor.entity_id == layout.entity_id)
            {
                if crate::ui::meeting::vote_eligible(player)
                    && crate::ui::meeting::point_in_card(layout.rect, mouse_pos)
                {
                    let is_currently_selected =
                        selected_vote.as_ref().map(|vote_target| match vote_target {
                            crate::entities::vote_target::VoteTarget::Player(id) => *id,
                            crate::entities::vote_target::VoteTarget::Skip => 0,
                        }) == Some(layout.entity_id);

                    pending_selection = if is_currently_selected {
                        None
                    } else {
                        Some(crate::entities::vote_target::VoteTarget::Player(
                            layout.entity_id,
                        ))
                    };

                    click_consumed = true;
                    break;
                }
            }
        }

        if !click_consumed {
            let skip_rect =
                crate::ui::meeting::skip_vote_control_rect(right_x, bottom_y, right_w);

            if crate::ui::meeting::point_in_card(skip_rect, mouse_pos) {
                pending_selection =
                    if matches!(
                        selected_vote,
                        Some(crate::entities::vote_target::VoteTarget::Skip)
                    ) {
                        None
                    } else {
                        Some(crate::entities::vote_target::VoteTarget::Skip)
                    };
            }
        }
    }

    *selected_vote = if local_can_vote {
        pending_selection
    } else {
        None
    };

    crate::ui::meeting::render_meeting_overlay(
        timer_remaining,
        &sorted_players,
        local_player_id,
        selected_vote,
        &card_layouts,
        phase,
        vote_tally,
        local_can_vote,
    );
}

pub fn render_verdict_screen(
    timer_remaining: f32,
    outcome: &crate::entities::meeting_outcome::MeetingOutcome,
    player_name: Option<String>,
) {
    let screen_w = screen_width();
    let screen_h = screen_height();

    draw_rectangle(
        0.0,
        0.0,
        screen_w,
        screen_h,
        Color::new(0.0, 0.0, 0.0, 1.0),
    );

    let full_message = match outcome {
        crate::entities::meeting_outcome::MeetingOutcome::NoElimination => {
            "No eliminations this time".to_string()
        }
        crate::entities::meeting_outcome::MeetingOutcome::Eliminated(_) => {
            match player_name {
                Some(name) => format!("{} was voted out", name),
                None => "Unknown was voted out".to_string(),
            }
        }
    };

    let elapsed = (5.0 - timer_remaining).clamp(0.0, 3.0);
    let total_chars = full_message.chars().count();

    let chars_to_show = if total_chars == 0 {
        0
    } else {
        ((elapsed / 3.0) * total_chars as f32).floor() as usize
    };

    let visible_text: String = full_message
        .chars()
        .take(chars_to_show)
        .collect();

    let font_size = 32;
    let full_dims = measure_text(&full_message, None, font_size, 1.0);
    let text_x = screen_w / 2.0 - full_dims.width / 2.0;
    let text_y = screen_h / 2.0 - full_dims.height / 2.0;

    draw_text(
        &visible_text,
        text_x,
        text_y,
        font_size as f32,
        WHITE,
    );
}

pub fn endgame_heading(
    outcome: &crate::systems::victory::VictoryOutcome,
) -> &'static str {
    match outcome {
        crate::systems::victory::VictoryOutcome::Robots(_) => "ROBOTS WIN",
        crate::systems::victory::VictoryOutcome::Threats(_) => "THREATS WIN",
        crate::systems::victory::VictoryOutcome::Neutral { .. } => {
            "VICTORY ACHIEVED"
        }
    }
}

pub fn endgame_reason(
    outcome: &crate::systems::victory::VictoryOutcome,
) -> &'static str {
    match outcome {
        crate::systems::victory::VictoryOutcome::Robots(
            crate::systems::victory::VictoryReason::AllThreatsEliminated,
        ) => "All threats have been eliminated.",

        crate::systems::victory::VictoryOutcome::Robots(
            crate::systems::victory::VictoryReason::TasksCompleted,
        ) => "Required task lists have been completed.",

        crate::systems::victory::VictoryOutcome::Robots(_) => {
            "Robots achieved victory."
        }

        crate::systems::victory::VictoryOutcome::Threats(
            crate::systems::victory::VictoryReason::ThreatParity,
        ) => "Threats reached population parity.",

        crate::systems::victory::VictoryOutcome::Threats(_) => {
            "Threats achieved victory."
        }

        crate::systems::victory::VictoryOutcome::Neutral { .. } => {
            "Victory condition achieved."
        }
    }
}

pub fn render_endgame_screen(
    map_data: &MapData,
    entity_manager: &mut EntityManager,
    local_player_id: EntityId,
    grid: &GameGrid,
    visibility_geometry: &VisibilityGeometry,
    overlay_state: &OverlayState,
    active_activity: &mut Option<ActiveActivity>,
    endgame_state: &crate::systems::app_state::EndGameState,
) {
    render_gameplay_screen(
        map_data,
        entity_manager,
        local_player_id,
        grid,
        visibility_geometry,
        overlay_state,
        active_activity,
    );

    set_default_camera();

    let screen_w = screen_width();
    let screen_h = screen_height();

    draw_rectangle(
        0.0,
        0.0,
        screen_w,
        screen_h,
        Color::new(0.0, 0.0, 0.0, 0.65),
    );

    let heading = endgame_heading(&endgame_state.outcome);
    let heading_font_size = 50;
    let heading_dims = measure_text(
        heading,
        None,
        heading_font_size,
        1.0,
    );

    let heading_x = screen_w / 2.0 - heading_dims.width / 2.0;
    let heading_y = screen_h * 0.35 - heading_dims.height / 2.0;

    draw_text(
        heading,
        heading_x,
        heading_y,
        heading_font_size as f32,
        WHITE,
    );

    let reason = endgame_reason(&endgame_state.outcome);
    let reason_font_size = 28;
    let reason_dims = measure_text(
        reason,
        None,
        reason_font_size,
        1.0,
    );

    let reason_x = screen_w / 2.0 - reason_dims.width / 2.0;
    let reason_y = heading_y + heading_dims.height + 20.0;

    draw_text(
        reason,
        reason_x,
        reason_y,
        reason_font_size as f32,
        LIGHTGRAY,
    );

    let footer = "Press ENTER to begin a new match";
    let footer_font_size = 20;
    let footer_dims = measure_text(
        footer,
        None,
        footer_font_size,
        1.0,
    );

    let footer_x = screen_w / 2.0 - footer_dims.width / 2.0;
    let footer_y = screen_h - 80.0;

    draw_text(
        footer,
        footer_x,
        footer_y,
        footer_font_size as f32,
        GRAY,
    );
}
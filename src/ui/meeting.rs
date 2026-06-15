use macroquad::prelude::*;

use crate::entities::id::EntityId;
use crate::entities::life_state::LifeState;
use crate::entities::player::Player;
use crate::entities::role::{Faction, Role};
use crate::entities::vote_tally::VoteTally;
use crate::entities::vote_target::VoteTarget;
use crate::systems::app_state::MeetingPhase;

const MEETING_DURATION: f32 = 10.0;

const CARD_WIDTH: f32 = 140.0;
const CARD_HEIGHT: f32 = 170.0;
const CARD_MARGIN: f32 = 12.0;
const PORTRAIT_SIZE: f32 = 64.0;
const VOTE_BORDER_GAP: f32 = 4.0;
const VOTE_BORDER_THICKNESS: f32 = 4.0;

const SKIP_CONTROL_WIDTH: f32 = 160.0;
const SKIP_CONTROL_HEIGHT: f32 = 36.0;

pub struct CardLayout {
    pub entity_id: EntityId,
    pub rect: Rect,
}

pub const MEETING_CHAT_MAX_CHARS: usize = 255;
const CHAT_INPUT_HEIGHT: f32 = 38.0;
const CHAT_PANEL_PADDING: f32 = 12.0;
const CHAT_LINE_HEIGHT: f32 = 18.0;
const CHAT_BODY_SIZE: f32 = 15.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeetingChatMessage {
    pub sender_entity_id: EntityId,
    pub sender_name: String,
    pub sender_life_state: LifeState,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MeetingChatState {
    pub messages: Vec<MeetingChatMessage>,
    pub input_buffer: String,
    pub input_focused: bool,
    pub scroll_offset_lines: usize,
}

impl MeetingChatState {
    pub fn new() -> Self {
        Self {
            messages: Vec::new(),
            input_buffer: String::new(),
            input_focused: false,
            scroll_offset_lines: 0,
        }
    }

    pub fn clear_for_new_meeting(&mut self) {
        self.messages.clear();
        self.input_buffer.clear();
        self.input_focused = false;
        self.scroll_offset_lines = 0;
    }

    pub fn append_message(&mut self, message: MeetingChatMessage) {
        self.messages.push(message);
        self.scroll_offset_lines = 0;
    }
}

impl Default for MeetingChatState {
    fn default() -> Self {
        Self::new()
    }
}


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MeetingRoleVisibility {
    HiddenDefaultRobot,
    VisibleKnownRole,
}

pub fn vote_eligible(player: &Player) -> bool {
    matches!(player.life_state, LifeState::Alive)
}

pub fn point_in_card(card_rect: Rect, mouse_pos: Vec2) -> bool {
    mouse_pos.x >= card_rect.x
        && mouse_pos.x <= card_rect.x + card_rect.w
        && mouse_pos.y >= card_rect.y
        && mouse_pos.y <= card_rect.y + card_rect.h
}

pub fn skip_vote_control_rect(panel_x: f32, panel_y: f32, panel_w: f32) -> Rect {
    let control_x = panel_x + (panel_w - SKIP_CONTROL_WIDTH) / 2.0;
    let control_y = panel_y + 48.0;

    Rect::new(
        control_x,
        control_y,
        SKIP_CONTROL_WIDTH,
        SKIP_CONTROL_HEIGHT,
    )
}

fn faction_colour(faction: Faction) -> Color {
    match faction {
        Faction::Robot => Color::new(0.25, 0.45, 0.85, 1.0),
        Faction::Threat => Color::new(0.85, 0.20, 0.20, 1.0),
    }
}

fn default_unknown_player_colour() -> Color {
    faction_colour(Faction::Robot)
}

fn muted_colour_from_base(base: Color) -> Color {
    let gray = (base.r + base.g + base.b) / 3.0;

    Color::new(
        gray * 0.45,
        gray * 0.45,
        gray * 0.45,
        base.a * 0.55,
    )
}

fn count_threat_players(players: &[&Player]) -> usize {
    players
        .iter()
        .filter(|player| player.role.faction == Faction::Threat)
        .count()
}

fn local_player_role(players: &[&Player], local_player_id: EntityId) -> Option<Role> {
    players
        .iter()
        .find(|player| player.actor.entity_id == local_player_id)
        .map(|player| player.role)
}

fn role_visibility_for_viewer(
    target: &Player,
    is_local: bool,
    local_role: Option<Role>,
    threat_count: usize,
) -> MeetingRoleVisibility {
    if is_local {
        return MeetingRoleVisibility::VisibleKnownRole;
    }

    let Some(local_role) = local_role else {
        return MeetingRoleVisibility::HiddenDefaultRobot;
    };

    if threat_count > 1
        && local_role.faction == Faction::Threat
        && target.role.faction == Faction::Threat
    {
        return MeetingRoleVisibility::VisibleKnownRole;
    }

    // Future extension point:
    // Role-specific reveal actions should add viewer-specific knowledge here.
    // Example future logic:
    // if viewer_has_revealed_target_role(local_player_id, target.entity_id) {
    //     return MeetingRoleVisibility::VisibleKnownRole;
    // }

    MeetingRoleVisibility::HiddenDefaultRobot
}

fn visible_card_colour(
    player: &Player,
    visibility: MeetingRoleVisibility,
) -> Color {
    let base_colour = match visibility {
        MeetingRoleVisibility::VisibleKnownRole => faction_colour(player.role.faction),
        MeetingRoleVisibility::HiddenDefaultRobot => default_unknown_player_colour(),
    };

    if player.is_alive() {
        base_colour
    } else {
        muted_colour_from_base(base_colour)
    }
}


pub fn visible_meeting_identity_colour(
    player: &Player,
    is_local: bool,
    local_role: Option<Role>,
    threat_count: usize,
) -> Color {
    let visibility = role_visibility_for_viewer(player, is_local, local_role, threat_count);
    visible_card_colour(player, visibility)
}

fn visible_role_text(
    player: &Player,
    visibility: MeetingRoleVisibility,
) -> &'static str {
    match visibility {
        MeetingRoleVisibility::VisibleKnownRole => player.role.kind.display_name(),
        MeetingRoleVisibility::HiddenDefaultRobot => "Unknown",
    }
}

fn draw_player_card(
    x: f32,
    y: f32,
    player: &Player,
    is_local: bool,
    local_role: Option<Role>,
    threat_count: usize,
) {
    let card_w = CARD_WIDTH;
    let card_h = CARD_HEIGHT;

    let visibility = role_visibility_for_viewer(
        player,
        is_local,
        local_role,
        threat_count,
    );

    let base_colour = visible_card_colour(player, visibility);

    draw_rectangle(
        x,
        y,
        card_w,
        card_h,
        Color::new(0.15, 0.15, 0.20, 1.0),
    );

    let border_colour = if player.is_alive() {
        base_colour
    } else {
        let gray = (base_colour.r + base_colour.g + base_colour.b) / 3.0;
        Color::new(gray * 0.6, gray * 0.6, gray * 0.6, 0.7)
    };

    draw_rectangle_lines(x, y, card_w, card_h, 3.0, border_colour);

    let name_text = &player.name;
    let name_size = 16.0;
    let name_dims = measure_text(name_text, None, name_size as u16, 1.0);
    let name_x = x + (card_w - name_dims.width) / 2.0;
    let name_y = y + 22.0;

    draw_text(
        name_text,
        name_x,
        name_y,
        name_size,
        if player.is_alive() { WHITE } else { DARKGRAY },
    );

    let portrait_x = x + (card_w - PORTRAIT_SIZE) / 2.0;
    let portrait_y = y + 38.0;
    let portrait_center_x = portrait_x + PORTRAIT_SIZE / 2.0;
    let portrait_center_y = portrait_y + PORTRAIT_SIZE / 2.0;
    let portrait_radius = PORTRAIT_SIZE / 2.0 - 4.0;

    draw_circle(
        portrait_center_x,
        portrait_center_y,
        portrait_radius,
        base_colour,
    );

    draw_circle_lines(
        portrait_center_x,
        portrait_center_y,
        portrait_radius,
        2.0,
        Color::new(0.3, 0.3, 0.35, 0.8),
    );

    let role_text = visible_role_text(player, visibility);
    let role_size = 14.0;
    let role_dims = measure_text(role_text, None, role_size as u16, 1.0);
    let role_x = x + (card_w - role_dims.width) / 2.0;
    let role_y = y + card_h - 28.0;

    draw_text(
        role_text,
        role_x,
        role_y,
        role_size,
        if player.is_alive() { LIGHTGRAY } else { DARKGRAY },
    );

    if !player.is_alive() {
        draw_dead_x(x, y, card_w, card_h);
    }
}

fn draw_dead_x(x: f32, y: f32, card_w: f32, card_h: f32) {
    let x_color = Color::new(0.9, 0.15, 0.15, 0.7);
    let line_width = 4.0;
    let margin = 28.0;

    draw_line(
        x + margin,
        y + margin,
        x + card_w - margin,
        y + card_h - margin,
        line_width,
        x_color,
    );

    draw_line(
        x + card_w - margin,
        y + margin,
        x + margin,
        y + card_h - margin,
        line_width,
        x_color,
    );
}

fn draw_vote_selection_border(card_rect: Rect) {
    let gap = VOTE_BORDER_GAP;
    let thickness = VOTE_BORDER_THICKNESS;

    let outer_x = card_rect.x - gap - thickness;
    let outer_y = card_rect.y - gap - thickness;
    let outer_w = card_rect.w + 2.0 * (gap + thickness);
    let outer_h = card_rect.h + 2.0 * (gap + thickness);

    draw_rectangle_lines(
        outer_x,
        outer_y,
        outer_w,
        outer_h,
        thickness * 2.0,
        BLACK,
    );

    let inner_x = card_rect.x - gap;
    let inner_y = card_rect.y - gap;
    let inner_w = card_rect.w + 2.0 * gap;
    let inner_h = card_rect.h + 2.0 * gap;

    draw_rectangle_lines(
        inner_x,
        inner_y,
        inner_w,
        inner_h,
        thickness,
        Color::new(0.85, 0.15, 0.15, 1.0),
    );
}

fn draw_skip_vote_control(rect: Rect, is_selected: bool, can_vote: bool) {
    let bg_color = if !can_vote {
        Color::new(0.12, 0.12, 0.15, 0.35)
    } else if is_selected {
        Color::new(0.85, 0.75, 0.10, 0.35)
    } else {
        Color::new(0.20, 0.20, 0.25, 0.6)
    };

    draw_rectangle(rect.x, rect.y, rect.w, rect.h, bg_color);

    let border_color = if !can_vote {
        DARKGRAY
    } else if is_selected {
        YELLOW
    } else {
        GRAY
    };

    draw_rectangle_lines(rect.x, rect.y, rect.w, rect.h, 2.0, border_color);

    let text = "SKIP VOTE";
    let text_size = 16.0;
    let text_dims = measure_text(text, None, text_size as u16, 1.0);
    let text_x = rect.x + (rect.w - text_dims.width) / 2.0;
    let text_y = rect.y + (rect.h - text_dims.height) / 2.0 + text_dims.height;

    draw_text(
        text,
        text_x,
        text_y,
        text_size,
        if !can_vote {
            DARKGRAY
        } else if is_selected {
            YELLOW
        } else {
            LIGHTGRAY
        },
    );
}

pub fn compute_player_grid_layout(
    panel_x: f32,
    panel_y: f32,
    panel_w: f32,
    panel_h: f32,
    players: &[&Player],
) -> Vec<CardLayout> {
    let player_count = players.len();

    if player_count == 0 {
        return vec![];
    }

    let padding = 20.0;
    let skip_rect = skip_vote_control_rect(panel_x, panel_y, panel_w);
    let grid_top = skip_rect.y + skip_rect.h + 20.0;
    let grid_bottom = panel_y + panel_h - padding;
    let avail_w = panel_w - 2.0 * padding;
    let avail_h = (grid_bottom - grid_top).max(0.0);

    let card_total_w = CARD_WIDTH + 2.0 * CARD_MARGIN;
    let card_total_h = CARD_HEIGHT + 2.0 * CARD_MARGIN;

    let cols = ((avail_w / card_total_w).floor() as usize).max(1);
    let rows = ((player_count + cols - 1) / cols).max(1);

    let grid_w = cols as f32 * card_total_w - 2.0 * CARD_MARGIN;
    let grid_h = rows as f32 * card_total_h - 2.0 * CARD_MARGIN;

    let grid_start_x = panel_x + padding + ((avail_w - grid_w).max(0.0)) / 2.0;
    let grid_start_y = grid_top + ((avail_h - grid_h).max(0.0)) / 2.0;

    let mut layouts = Vec::with_capacity(player_count);

    for i in 0..player_count {
        let col = i % cols;
        let row = i / cols;

        let cx = grid_start_x + (col as f32) * card_total_w;
        let cy = grid_start_y + (row as f32) * card_total_h;

        layouts.push(CardLayout {
            entity_id: players[i].actor.entity_id,
            rect: Rect::new(cx, cy, CARD_WIDTH, CARD_HEIGHT),
        });
    }

    layouts
}

pub fn render_meeting_overlay(
    timer_remaining: f32,
    players: &[&Player],
    local_player_id: EntityId,
    selected_vote: &Option<VoteTarget>,
    card_layouts: &[CardLayout],
    phase: MeetingPhase,
    vote_tally: &Option<VoteTally>,
    local_can_vote: bool,
) {
    set_default_camera();

    let screen_w = screen_width();
    let screen_h = screen_height();

    let threat_count = count_threat_players(players);
    let local_role = local_player_role(players, local_player_id);

    draw_rectangle(
        0.0,
        0.0,
        screen_w,
        screen_h,
        Color::new(0.12, 0.12, 0.15, 1.0),
    );

    let top_h = screen_h * 0.35;

    draw_rectangle(
        0.0,
        0.0,
        screen_w,
        top_h,
        Color::new(0.15, 0.15, 0.20, 1.0),
    );

    draw_line(0.0, top_h, screen_w, top_h, 2.0, GRAY);

    let title = "EMERGENCY MEETING";
    let title_size = 56.0;
    let title_dims = measure_text(title, None, title_size as u16, 1.0);
    let title_x = (screen_w - title_dims.width) / 2.0;
    let title_y = top_h * 0.18 + title_dims.height;

    draw_text(title, title_x, title_y, title_size, RED);

    let bar_width = screen_w * 0.75;
    let bar_height = 30.0;
    let bar_x = (screen_w - bar_width) / 2.0;
    let bar_y = top_h * 0.48;

    let skip_title = "SKIPPED VOTES";
    let skip_size = 24.0;
    let skip_dims = measure_text(skip_title, None, skip_size as u16, 1.0);
    let skip_x = (screen_w - skip_dims.width) / 2.0;

    let skip_y = if matches!(phase, MeetingPhase::Discussion) {
        let progress = (timer_remaining / MEETING_DURATION).clamp(0.0, 1.0);

        draw_rectangle(
            bar_x,
            bar_y,
            bar_width,
            bar_height,
            Color::new(0.3, 0.3, 0.3, 0.8),
        );

        draw_rectangle(
            bar_x,
            bar_y,
            bar_width * progress,
            bar_height,
            RED,
        );

        draw_rectangle_lines(bar_x, bar_y, bar_width, bar_height, 2.0, WHITE);

        let remaining_secs = timer_remaining.ceil() as i32;
        let secs_text = format!("{}s", remaining_secs.max(0));
        let secs_size = 28.0;
        let secs_dims = measure_text(&secs_text, None, secs_size as u16, 1.0);
        let secs_x = (screen_w - secs_dims.width) / 2.0;
        let secs_y = bar_y + bar_height + 15.0;

        draw_text(&secs_text, secs_x, secs_y, secs_size, WHITE);

        bar_y + bar_height + 65.0
    } else {
        top_h * 0.72
    };

    draw_text(skip_title, skip_x, skip_y, skip_size, GRAY);

    match phase {
        MeetingPhase::Discussion => {
            let skip_sub = if local_can_vote {
                "(No votes revealed)"
            } else {
                "(Ghosts cannot vote)"
            };

            let skip_sub_dims =
                measure_text(skip_sub, None, (skip_size - 4.0) as u16, 1.0);

            draw_text(
                skip_sub,
                (screen_w - skip_sub_dims.width) / 2.0,
                skip_y + 30.0,
                skip_size - 4.0,
                DARKGRAY,
            );
        }

        MeetingPhase::Results => {
            if let Some(tally) = vote_tally {
                let count_text = format!("{}", tally.skip_votes);
                let count_size = 48.0;
                let count_dims =
                    measure_text(&count_text, None, count_size as u16, 1.0);

                draw_text(
                    &count_text,
                    (screen_w - count_dims.width) / 2.0,
                    skip_y + 30.0,
                    count_size,
                    YELLOW,
                );
            } else {
                let skip_sub = "(No votes cast)";
                let skip_sub_dims =
                    measure_text(skip_sub, None, (skip_size - 4.0) as u16, 1.0);

                draw_text(
                    skip_sub,
                    (screen_w - skip_sub_dims.width) / 2.0,
                    skip_y + 30.0,
                    skip_size - 4.0,
                    DARKGRAY,
                );
            }
        }
    }

    let bottom_y = top_h;
    let bottom_h = screen_h - top_h;

    let left_w = screen_w / 3.0;
    let left_x = 0.0;

    draw_rectangle(
        left_x,
        bottom_y,
        left_w,
        bottom_h,
        Color::new(0.10, 0.10, 0.14, 0.95),
    );

    draw_rectangle_lines(left_x, bottom_y, left_w, bottom_h, 2.0, GRAY);

    let chat_title = "CHAT";
    let chat_sub = "(No messages)";
    let panel_size = 24.0;

    let chat_dims = measure_text(chat_title, None, panel_size as u16, 1.0);
    let chat_x = (left_w - chat_dims.width) / 2.0;
    let chat_y = bottom_y + bottom_h * 0.35;

    draw_text(chat_title, chat_x, chat_y, panel_size, LIGHTGRAY);

    let chat_sub_dims = measure_text(chat_sub, None, (panel_size - 4.0) as u16, 1.0);

    draw_text(
        chat_sub,
        (left_w - chat_sub_dims.width) / 2.0,
        chat_y + 30.0,
        panel_size - 4.0,
        DARKGRAY,
    );

    let right_w = screen_w * 2.0 / 3.0;
    let right_x = left_w;

    draw_rectangle(
        right_x,
        bottom_y,
        right_w,
        bottom_h,
        Color::new(0.10, 0.10, 0.14, 0.95),
    );

    draw_rectangle_lines(right_x, bottom_y, right_w, bottom_h, 2.0, GRAY);

    let player_title = "PLAYERS";
    let player_title_size = 24.0;
    let player_title_dims =
        measure_text(player_title, None, player_title_size as u16, 1.0);
    let player_title_x = right_x + (right_w - player_title_dims.width) / 2.0;
    let player_title_y = bottom_y + 18.0;

    draw_text(
        player_title,
        player_title_x,
        player_title_y,
        player_title_size,
        LIGHTGRAY,
    );

    let skip_rect = skip_vote_control_rect(right_x, bottom_y, right_w);
    let skip_is_selected = local_can_vote && matches!(selected_vote, Some(VoteTarget::Skip));
    draw_skip_vote_control(skip_rect, skip_is_selected, local_can_vote);

    for (i, player) in players.iter().enumerate() {
        let is_local = player.actor.entity_id == local_player_id;

        if i < card_layouts.len() {
            let layout = &card_layouts[i];

            draw_player_card(
                layout.rect.x,
                layout.rect.y,
                player,
                is_local,
                local_role,
                threat_count,
            );

            if local_can_vote {
                if let Some(VoteTarget::Player(id)) = selected_vote {
                    if *id == player.actor.entity_id {
                        draw_vote_selection_border(layout.rect);
                    }
                }
            }
        }
    }

    if matches!(phase, MeetingPhase::Results) {
        if let Some(tally) = vote_tally {
            for layout in card_layouts {
                if let Some(player) = players
                    .iter()
                    .find(|p| p.actor.entity_id == layout.entity_id)
                {
                    let vote_count = tally
                        .player_votes
                        .get(&player.actor.entity_id)
                        .copied()
                        .unwrap_or(0);

                    let count_text = format!("Votes: {}", vote_count);
                    let count_size = 16.0;
                    let count_dims =
                        measure_text(&count_text, None, count_size as u16, 1.0);
                    let text_x = layout.rect.x + (CARD_WIDTH - count_dims.width) / 2.0;
                    let text_y = layout.rect.y + CARD_HEIGHT + 18.0;

                    draw_text(
                        &count_text,
                        text_x,
                        text_y,
                        count_size,
                        WHITE,
                    );
                }
            }
        }
    }
}

pub fn update_meeting_chat_input(chat_state: &mut MeetingChatState) -> Option<String> {
    let panel_rect = meeting_chat_panel_rect();
    let input_rect = meeting_chat_input_rect(panel_rect);
    let mouse = mouse_position();
    let mouse_pos = vec2(mouse.0, mouse.1);

    if is_mouse_button_pressed(MouseButton::Left) {
        chat_state.input_focused = point_in_rect(input_rect, mouse_pos);
    }

    if chat_state.input_focused && is_key_pressed(KeyCode::Escape) {
        chat_state.input_focused = false;
    }

    let wheel = mouse_wheel().1;
    if wheel.abs() > f32::EPSILON && point_in_rect(panel_rect, mouse_pos) {
        if wheel < 0.0 {
            chat_state.scroll_offset_lines = chat_state.scroll_offset_lines.saturating_add(3);
        } else {
            chat_state.scroll_offset_lines = chat_state.scroll_offset_lines.saturating_sub(3);
        }
    }

    if !chat_state.input_focused {
        return None;
    }

    while let Some(ch) = get_char_pressed() {
        if is_printable_ascii(ch) && chat_state.input_buffer.chars().count() < MEETING_CHAT_MAX_CHARS {
            chat_state.input_buffer.push(ch);
        }
    }

    if is_key_pressed(KeyCode::Backspace) {
        chat_state.input_buffer.pop();
    }

    if is_key_pressed(KeyCode::Enter) {
        let submitted = sanitize_chat_text(&chat_state.input_buffer);
        if submitted.is_empty() {
            chat_state.input_buffer.clear();
            return None;
        }
        chat_state.input_buffer.clear();
        chat_state.scroll_offset_lines = 0;
        return Some(submitted);
    }

    None
}

fn sanitize_chat_text(text: &str) -> String {
    text.chars()
        .filter(|ch| is_printable_ascii(*ch))
        .take(MEETING_CHAT_MAX_CHARS)
        .collect::<String>()
        .trim()
        .to_string()
}

fn is_printable_ascii(ch: char) -> bool {
    matches!(ch as u32, 0x20..=0x7E)
}

fn meeting_chat_panel_rect() -> Rect {
    let screen_h = screen_height();
    let top_h = screen_h * 0.35;
    Rect::new(0.0, top_h, screen_width() / 3.0, screen_h - top_h)
}

fn meeting_chat_input_rect(panel_rect: Rect) -> Rect {
    Rect::new(
        panel_rect.x + CHAT_PANEL_PADDING,
        panel_rect.y + panel_rect.h - CHAT_PANEL_PADDING - CHAT_INPUT_HEIGHT,
        panel_rect.w - CHAT_PANEL_PADDING * 2.0,
        CHAT_INPUT_HEIGHT,
    )
}

fn point_in_rect(rect: Rect, point: Vec2) -> bool {
    point.x >= rect.x
        && point.x <= rect.x + rect.w
        && point.y >= rect.y
        && point.y <= rect.y + rect.h
}

fn message_visible_to_local(message: &MeetingChatMessage, local_player: Option<&Player>) -> bool {
    if matches!(message.sender_life_state, LifeState::Alive) {
        return true;
    }
    local_player
        .map(|player| !matches!(player.life_state, LifeState::Alive))
        .unwrap_or(false)
}

fn draw_meeting_chat_panel(
    panel_rect: Rect,
    chat_state: &MeetingChatState,
    players: &[&Player],
    local_player_id: EntityId,
    local_role: Option<Role>,
    threat_count: usize,
) {
    let title = "CHAT";
    let title_size = 22.0;
    let title_dims = measure_text(title, None, title_size as u16, 1.0);
    draw_text(
        title,
        panel_rect.x + (panel_rect.w - title_dims.width) / 2.0,
        panel_rect.y + 30.0,
        title_size,
        LIGHTGRAY,
    );

    let input_rect = meeting_chat_input_rect(panel_rect);
    let messages_rect = Rect::new(
        panel_rect.x + CHAT_PANEL_PADDING,
        panel_rect.y + 44.0,
        panel_rect.w - CHAT_PANEL_PADDING * 2.0,
        input_rect.y - panel_rect.y - 56.0,
    );

    draw_rectangle(messages_rect.x, messages_rect.y, messages_rect.w, messages_rect.h, Color::new(0.07, 0.07, 0.10, 0.85));
    draw_rectangle_lines(messages_rect.x, messages_rect.y, messages_rect.w, messages_rect.h, 1.0, Color::new(0.35, 0.35, 0.42, 0.8));

    let local_player = players.iter().copied().find(|player| player.actor.entity_id == local_player_id);
    let mut lines: Vec<(Option<EntityId>, String, bool)> = Vec::new();
    for message in chat_state.messages.iter().filter(|message| message_visible_to_local(message, local_player)) {
        lines.push((Some(message.sender_entity_id), format!("{}:", message.sender_name), true));
        for wrapped in wrap_chat_text(&message.text, messages_rect.w - 16.0, CHAT_BODY_SIZE) {
            lines.push((Some(message.sender_entity_id), wrapped, false));
        }
    }

    let visible_line_count = ((messages_rect.h - 12.0) / CHAT_LINE_HEIGHT).floor().max(1.0) as usize;
    let max_scroll = lines.len().saturating_sub(visible_line_count);
    let scroll = chat_state.scroll_offset_lines.min(max_scroll);
    let start_index = lines.len().saturating_sub(visible_line_count + scroll);
    let end_index = lines.len().saturating_sub(scroll);

    if lines.is_empty() {
        let empty = "(No messages)";
        let dims = measure_text(empty, None, CHAT_BODY_SIZE as u16, 1.0);
        draw_text(empty, messages_rect.x + (messages_rect.w - dims.width) / 2.0, messages_rect.y + messages_rect.h / 2.0, CHAT_BODY_SIZE, DARKGRAY);
    } else {
        let mut y = messages_rect.y + 18.0;
        for (sender_id, text, is_name_line) in &lines[start_index..end_index] {
            let colour = if *is_name_line {
                sender_id
                    .and_then(|id| players.iter().copied().find(|player| player.actor.entity_id == id))
                    .map(|player| visible_meeting_identity_colour(player, player.actor.entity_id == local_player_id, local_role, threat_count))
                    .unwrap_or(LIGHTGRAY)
            } else {
                WHITE
            };
            draw_text(text, messages_rect.x + 8.0, y, CHAT_BODY_SIZE, colour);
            y += CHAT_LINE_HEIGHT;
        }
    }

    let input_bg = if chat_state.input_focused { Color::new(0.18, 0.18, 0.23, 1.0) } else { Color::new(0.11, 0.11, 0.15, 1.0) };
    draw_rectangle(input_rect.x, input_rect.y, input_rect.w, input_rect.h, input_bg);
    draw_rectangle_lines(input_rect.x, input_rect.y, input_rect.w, input_rect.h, 2.0, if chat_state.input_focused { YELLOW } else { GRAY });

    let display_text = if chat_state.input_buffer.is_empty() && !chat_state.input_focused { "Click to type...".to_string() } else { chat_state.input_buffer.clone() };
    let input_colour = if chat_state.input_buffer.is_empty() && !chat_state.input_focused { DARKGRAY } else { WHITE };
    let clipped = clip_text_to_width(&display_text, input_rect.w - 70.0, CHAT_BODY_SIZE);
    draw_text(&clipped, input_rect.x + 8.0, input_rect.y + 24.0, CHAT_BODY_SIZE, input_colour);

    let count_text = format!("{}/{}", chat_state.input_buffer.chars().count(), MEETING_CHAT_MAX_CHARS);
    let count_dims = measure_text(&count_text, None, 12, 1.0);
    draw_text(&count_text, input_rect.x + input_rect.w - count_dims.width - 8.0, input_rect.y + 24.0, 12.0, DARKGRAY);
}

fn wrap_chat_text(text: &str, max_width: f32, font_size: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let candidate = if current.is_empty() { word.to_string() } else { format!("{} {}", current, word) };
        if measure_text(&candidate, None, font_size as u16, 1.0).width <= max_width {
            current = candidate;
        } else {
            if !current.is_empty() {
                lines.push(current);
            }
            current = word.to_string();
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn clip_text_to_width(text: &str, max_width: f32, font_size: f32) -> String {
    if measure_text(text, None, font_size as u16, 1.0).width <= max_width {
        return text.to_string();
    }
    let mut clipped = text.to_string();
    while !clipped.is_empty() && measure_text(&format!("...{}", clipped), None, font_size as u16, 1.0).width > max_width {
        clipped.remove(0);
    }
    format!("...{}", clipped)
}

pub fn render_meeting_overlay_with_chat(
    timer_remaining: f32,
    players: &[&Player],
    local_player_id: EntityId,
    selected_vote: &Option<VoteTarget>,
    card_layouts: &[CardLayout],
    phase: MeetingPhase,
    vote_tally: &Option<VoteTally>,
    local_can_vote: bool,
    chat_state: &MeetingChatState,
) {
    set_default_camera();

    let screen_w = screen_width();
    let screen_h = screen_height();

    let threat_count = count_threat_players(players);
    let local_role = local_player_role(players, local_player_id);

    draw_rectangle(
        0.0,
        0.0,
        screen_w,
        screen_h,
        Color::new(0.12, 0.12, 0.15, 1.0),
    );

    let top_h = screen_h * 0.35;

    draw_rectangle(
        0.0,
        0.0,
        screen_w,
        top_h,
        Color::new(0.15, 0.15, 0.20, 1.0),
    );

    draw_line(0.0, top_h, screen_w, top_h, 2.0, GRAY);

    let title = "EMERGENCY MEETING";
    let title_size = 56.0;
    let title_dims = measure_text(title, None, title_size as u16, 1.0);
    let title_x = (screen_w - title_dims.width) / 2.0;
    let title_y = top_h * 0.18 + title_dims.height;

    draw_text(title, title_x, title_y, title_size, RED);

    let bar_width = screen_w * 0.75;
    let bar_height = 30.0;
    let bar_x = (screen_w - bar_width) / 2.0;
    let bar_y = top_h * 0.48;

    let skip_title = "SKIPPED VOTES";
    let skip_size = 24.0;
    let skip_dims = measure_text(skip_title, None, skip_size as u16, 1.0);
    let skip_x = (screen_w - skip_dims.width) / 2.0;

    let skip_y = if matches!(phase, MeetingPhase::Discussion) {
        let progress = (timer_remaining / MEETING_DURATION).clamp(0.0, 1.0);

        draw_rectangle(
            bar_x,
            bar_y,
            bar_width,
            bar_height,
            Color::new(0.3, 0.3, 0.3, 0.8),
        );

        draw_rectangle(
            bar_x,
            bar_y,
            bar_width * progress,
            bar_height,
            RED,
        );

        draw_rectangle_lines(bar_x, bar_y, bar_width, bar_height, 2.0, WHITE);

        let remaining_secs = timer_remaining.ceil() as i32;
        let secs_text = format!("{}s", remaining_secs.max(0));
        let secs_size = 28.0;
        let secs_dims = measure_text(&secs_text, None, secs_size as u16, 1.0);
        let secs_x = (screen_w - secs_dims.width) / 2.0;
        let secs_y = bar_y + bar_height + 15.0;

        draw_text(&secs_text, secs_x, secs_y, secs_size, WHITE);

        bar_y + bar_height + 65.0
    } else {
        top_h * 0.72
    };

    draw_text(skip_title, skip_x, skip_y, skip_size, GRAY);

    match phase {
        MeetingPhase::Discussion => {
            let skip_sub = if local_can_vote {
                "(No votes revealed)"
            } else {
                "(Ghosts cannot vote)"
            };

            let skip_sub_dims =
                measure_text(skip_sub, None, (skip_size - 4.0) as u16, 1.0);

            draw_text(
                skip_sub,
                (screen_w - skip_sub_dims.width) / 2.0,
                skip_y + 30.0,
                skip_size - 4.0,
                DARKGRAY,
            );
        }

        MeetingPhase::Results => {
            if let Some(tally) = vote_tally {
                let count_text = format!("{}", tally.skip_votes);
                let count_size = 48.0;
                let count_dims =
                    measure_text(&count_text, None, count_size as u16, 1.0);

                draw_text(
                    &count_text,
                    (screen_w - count_dims.width) / 2.0,
                    skip_y + 30.0,
                    count_size,
                    YELLOW,
                );
            } else {
                let skip_sub = "(No votes cast)";
                let skip_sub_dims =
                    measure_text(skip_sub, None, (skip_size - 4.0) as u16, 1.0);

                draw_text(
                    skip_sub,
                    (screen_w - skip_sub_dims.width) / 2.0,
                    skip_y + 30.0,
                    skip_size - 4.0,
                    DARKGRAY,
                );
            }
        }
    }

    let bottom_y = top_h;
    let bottom_h = screen_h - top_h;

    let left_w = screen_w / 3.0;
    let left_x = 0.0;

    draw_rectangle(
        left_x,
        bottom_y,
        left_w,
        bottom_h,
        Color::new(0.10, 0.10, 0.14, 0.95),
    );

    draw_rectangle_lines(left_x, bottom_y, left_w, bottom_h, 2.0, GRAY);

    draw_meeting_chat_panel(
        Rect::new(left_x, bottom_y, left_w, bottom_h),
        chat_state,
        players,
        local_player_id,
        local_role,
        threat_count,
    );

    let right_w = screen_w * 2.0 / 3.0;
    let right_x = left_w;

    draw_rectangle(
        right_x,
        bottom_y,
        right_w,
        bottom_h,
        Color::new(0.10, 0.10, 0.14, 0.95),
    );

    draw_rectangle_lines(right_x, bottom_y, right_w, bottom_h, 2.0, GRAY);

    let player_title = "PLAYERS";
    let player_title_size = 24.0;
    let player_title_dims =
        measure_text(player_title, None, player_title_size as u16, 1.0);
    let player_title_x = right_x + (right_w - player_title_dims.width) / 2.0;
    let player_title_y = bottom_y + 18.0;

    draw_text(
        player_title,
        player_title_x,
        player_title_y,
        player_title_size,
        LIGHTGRAY,
    );

    let skip_rect = skip_vote_control_rect(right_x, bottom_y, right_w);
    let skip_is_selected = local_can_vote && matches!(selected_vote, Some(VoteTarget::Skip));
    draw_skip_vote_control(skip_rect, skip_is_selected, local_can_vote);

    for (i, player) in players.iter().enumerate() {
        let is_local = player.actor.entity_id == local_player_id;

        if i < card_layouts.len() {
            let layout = &card_layouts[i];

            draw_player_card(
                layout.rect.x,
                layout.rect.y,
                player,
                is_local,
                local_role,
                threat_count,
            );

            if local_can_vote {
                if let Some(VoteTarget::Player(id)) = selected_vote {
                    if *id == player.actor.entity_id {
                        draw_vote_selection_border(layout.rect);
                    }
                }
            }
        }
    }

    if matches!(phase, MeetingPhase::Results) {
        if let Some(tally) = vote_tally {
            for layout in card_layouts {
                if let Some(player) = players
                    .iter()
                    .find(|p| p.actor.entity_id == layout.entity_id)
                {
                    let vote_count = tally
                        .player_votes
                        .get(&player.actor.entity_id)
                        .copied()
                        .unwrap_or(0);

                    let count_text = format!("Votes: {}", vote_count);
                    let count_size = 16.0;
                    let count_dims =
                        measure_text(&count_text, None, count_size as u16, 1.0);
                    let text_x = layout.rect.x + (CARD_WIDTH - count_dims.width) / 2.0;
                    let text_y = layout.rect.y + CARD_HEIGHT + 18.0;

                    draw_text(
                        &count_text,
                        text_x,
                        text_y,
                        count_size,
                        WHITE,
                    );
                }
            }
        }
    }
}

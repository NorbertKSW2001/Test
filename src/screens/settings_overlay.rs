use macroquad::prelude::*;

use crate::entities::role::RoleKind;
use crate::systems::app_state::SharedOverlayState;
use crate::systems::match_setup::HostRolePool;

pub fn update_and_render(shared_overlay_state: &mut SharedOverlayState) {
    if !shared_overlay_state.is_settings() {
        return;
    }

    render_backdrop();
    render_settings_panel();

    if is_key_pressed(KeyCode::Escape) {
        *shared_overlay_state = SharedOverlayState::None;
    }
}

pub fn update_and_render_role_settings(
    shared_overlay_state: &mut SharedOverlayState,
    host_role_pool: &mut HostRolePool,
    player_count: usize,
) {
    if !shared_overlay_state.is_role_settings() {
        return;
    }

    let max_threats = player_count.saturating_sub(1).max(1);

    if is_key_pressed(KeyCode::Up)
        || is_key_pressed(KeyCode::Right)
        || is_key_pressed(KeyCode::Equal)
        || is_key_pressed(KeyCode::KpAdd)
    {
        host_role_pool.threat_count =
            (host_role_pool.threat_count + 1).min(max_threats);
    }

    if is_key_pressed(KeyCode::Down)
        || is_key_pressed(KeyCode::Left)
        || is_key_pressed(KeyCode::Minus)
        || is_key_pressed(KeyCode::KpSubtract)
    {
        host_role_pool.threat_count =
            host_role_pool.threat_count.saturating_sub(1).max(1);
    }

    host_role_pool.ensure_mvp_valid();

    render_backdrop();
    render_role_settings_panel(host_role_pool, player_count, max_threats, false);

    if is_key_pressed(KeyCode::Escape) {
        *shared_overlay_state = SharedOverlayState::None;
    }
}

pub fn update_and_render_role_settings_read_only(
    shared_overlay_state: &mut SharedOverlayState,
    host_role_pool: &HostRolePool,
    player_count: usize,
) {
    if !shared_overlay_state.is_role_settings() {
        return;
    }

    let max_threats = player_count.saturating_sub(1).max(1);

    render_backdrop();
    render_role_settings_panel(host_role_pool, player_count, max_threats, true);

    if is_key_pressed(KeyCode::Escape) {
        *shared_overlay_state = SharedOverlayState::None;
    }
}

fn render_backdrop() {
    set_default_camera();

    draw_rectangle(
        0.0,
        0.0,
        screen_width(),
        screen_height(),
        Color::new(0.0, 0.0, 0.0, 0.55),
    );
}

fn panel_rect(preferred_w: f32, preferred_h: f32) -> Rect {
    let margin = 24.0;

    let available_w = (screen_width() - margin * 2.0).max(320.0);
    let available_h = (screen_height() - margin * 2.0).max(280.0);

    let w = preferred_w.min(available_w).max(320.0);
    let h = preferred_h.min(available_h).max(280.0);

    Rect::new(
        screen_width() * 0.5 - w * 0.5,
        screen_height() * 0.5 - h * 0.5,
        w,
        h,
    )
}

fn draw_panel(rect: Rect) {
    draw_rectangle(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        Color::new(0.10, 0.10, 0.14, 0.96),
    );

    draw_rectangle_lines(rect.x, rect.y, rect.w, rect.h, 3.0, GRAY);
}

fn render_settings_panel() {
    let rect = panel_rect(640.0, 430.0);
    draw_panel(rect);

    let left = rect.x + 42.0;
    let content_w = rect.w - 84.0;

    let mut y = rect.y + 58.0;

    y = draw_centered_title("Settings", rect, y, 38.0);
    y += 28.0;

    y = draw_wrapped_text(
        "Shared settings overlay placeholder.",
        left,
        y,
        content_w,
        22.0,
        LIGHTGRAY,
    );

    y += 12.0;

    y = draw_wrapped_text(
        "This overlay can be opened from menu, lobby, or in-game. Future options can live here without needing separate screen-specific menus.",
        left,
        y,
        content_w,
        20.0,
        GRAY,
    );

    y += 20.0;

    let _ = draw_wrapped_text(
        "Future options: Audio, Controls, Display, Accessibility.",
        left,
        y,
        content_w,
        20.0,
        LIGHTGRAY,
    );

    draw_close_hint(rect);
}

fn render_role_settings_panel(
    host_role_pool: &HostRolePool,
    player_count: usize,
    max_threats: usize,
    read_only: bool,
) {
    let rect = panel_rect(720.0, 520.0);
    draw_panel(rect);

    let left = rect.x + 42.0;
    let content_w = rect.w - 84.0;

    let title = if read_only {
        "Role Settings (Read Only)"
    } else {
        "Role Settings"
    };

    let mut y = rect.y + 58.0;

    y = draw_centered_title(title, rect, y, 36.0);
    y += 24.0;

    y = draw_wrapped_text(
        "Enabled MVP Roles",
        left,
        y,
        content_w,
        24.0,
        YELLOW,
    );

    y += 8.0;

    y = draw_role_line(left + 18.0, y, content_w - 18.0, RoleKind::Robot, true);
    y = draw_role_line(left + 18.0, y, content_w - 18.0, RoleKind::Virus, true);

    y += 18.0;

    let threat_text = format!(
        "Threat Count: {} / {}",
        host_role_pool.threat_count,
        max_threats
    );

    y = draw_wrapped_text(
        &threat_text,
        left,
        y,
        content_w,
        26.0,
        WHITE,
    );

    y += 10.0;

    let players_text = format!("Lobby Players: {}", player_count);

    y = draw_wrapped_text(
        &players_text,
        left,
        y,
        content_w,
        20.0,
        GRAY,
    );

    y += 14.0;

    if read_only {
        y = draw_wrapped_text(
            "Only the host can change role settings. Client screens receive this role pool from the host lobby snapshot.",
            left,
            y,
            content_w,
            19.0,
            LIGHTGRAY,
        );
    } else {
        y = draw_wrapped_text(
            "Use Left/Right, Up/Down, or +/- to adjust the threat count.",
            left,
            y,
            content_w,
            19.0,
            LIGHTGRAY,
        );
    }

    y += 12.0;

    y = draw_wrapped_text(
        "Roles stay linked to factions through RoleKind::default_faction(). The network sends role kind as source of truth; faction is derived.",
        left,
        y,
        content_w,
        18.0,
        DARKGRAY,
    );

    let bottom_limit = rect.y + rect.h - 58.0;

    if y > bottom_limit {
        draw_text(
            "Some text may be hidden at this window size.",
            left,
            bottom_limit,
            16.0,
            ORANGE,
        );
    }

    draw_close_hint(rect);
}

fn draw_centered_title(
    title: &str,
    rect: Rect,
    y: f32,
    size: f32,
) -> f32 {
    let dims = measure_text(title, None, size as u16, 1.0);

    draw_text(
        title,
        rect.x + rect.w * 0.5 - dims.width * 0.5,
        y,
        size,
        WHITE,
    );

    y + size + 6.0
}

fn draw_role_line(
    x: f32,
    y: f32,
    max_width: f32,
    role_kind: RoleKind,
    locked: bool,
) -> f32 {
    let lock_text = if locked { " locked" } else { "" };

    let line = format!(
        "[x] {} ({:?}){}",
        role_kind.display_name(),
        role_kind.default_faction(),
        lock_text
    );

    draw_wrapped_text(&line, x, y, max_width, 21.0, LIGHTGRAY)
}

fn draw_wrapped_text(
    text: &str,
    x: f32,
    y: f32,
    max_width: f32,
    size: f32,
    color: Color,
) -> f32 {
    let lines = wrap_text(text, max_width, size);
    let line_height = size + 6.0;

    let mut current_y = y;

    for line in lines {
        draw_text(&line, x, current_y, size, color);
        current_y += line_height;
    }

    current_y
}

fn wrap_text(text: &str, max_width: f32, size: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();

    for word in text.split_whitespace() {
        let candidate = if current.is_empty() {
            word.to_string()
        } else {
            format!("{} {}", current, word)
        };

        let candidate_width = measure_text(&candidate, None, size as u16, 1.0).width;

        if candidate_width <= max_width || current.is_empty() {
            current = candidate;
        } else {
            lines.push(current);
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

fn draw_close_hint(rect: Rect) {
    let close_text = "Press ESC to close";
    let size = 20.0;
    let close_dims = measure_text(close_text, None, size as u16, 1.0);

    draw_text(
        close_text,
        rect.x + rect.w * 0.5 - close_dims.width * 0.5,
        rect.y + rect.h - 28.0,
        size,
        YELLOW,
    );
}
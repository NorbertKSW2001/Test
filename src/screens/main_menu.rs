use macroquad::prelude::*;

use crate::screens::settings_overlay;
use crate::systems::app_state::SharedOverlayState;

#[derive(Debug, Clone)]
pub struct MainMenuState {
    pub join_code_overlay_open: bool,
    pub join_code_input: String,
    pub status_message: Option<String>,
}

impl MainMenuState {
    pub fn new() -> Self {
        Self {
            join_code_overlay_open: false,
            join_code_input: String::new(),
            status_message: None,
        }
    }

    pub fn open_join_overlay(&mut self) {
        self.join_code_overlay_open = true;
        self.join_code_input.clear();
        self.status_message = None;
    }

    pub fn close_join_overlay(&mut self) {
        self.join_code_overlay_open = false;
        self.join_code_input.clear();
    }

    pub fn set_status_message(&mut self, message: impl Into<String>) {
        self.status_message = Some(message.into());
    }

    pub fn clear_status_message(&mut self) {
        self.status_message = None;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MainMenuOutcome {
    Continue,
    HostGame,
    JoinGame {
        room_code: String,
    },
}

pub fn update_and_render(
    shared_overlay_state: &mut SharedOverlayState,
    main_menu_state: &mut MainMenuState,
) -> MainMenuOutcome {
    set_default_camera();
    clear_background(Color::new(0.04, 0.04, 0.07, 1.0));

    draw_title();

    let host_clicked = draw_menu_button(
        screen_width() * 0.5 - 150.0,
        screen_height() * 0.50,
        300.0,
        58.0,
        "Host Game",
    );

    let join_clicked = draw_menu_button(
        screen_width() * 0.5 - 150.0,
        screen_height() * 0.50 + 76.0,
        300.0,
        58.0,
        "Join Game",
    );

    let settings_clicked = draw_menu_button(
        screen_width() * 0.5 - 150.0,
        screen_height() * 0.50 + 152.0,
        300.0,
        58.0,
        "Settings",
    );

    draw_status_message(main_menu_state);
    draw_footer();

    if shared_overlay_state.is_open() {
        settings_overlay::update_and_render(shared_overlay_state);
        return MainMenuOutcome::Continue;
    }

    if main_menu_state.join_code_overlay_open {
        return update_and_render_join_overlay(main_menu_state);
    }

    if settings_clicked || is_key_pressed(KeyCode::F10) {
        *shared_overlay_state = SharedOverlayState::Settings;
        return MainMenuOutcome::Continue;
    }

    if join_clicked {
        main_menu_state.open_join_overlay();
        return MainMenuOutcome::Continue;
    }

    if host_clicked || is_key_pressed(KeyCode::Enter) {
        main_menu_state.clear_status_message();
        return MainMenuOutcome::HostGame;
    }

    MainMenuOutcome::Continue
}

fn draw_title() {
    let title = "We, Robots";
    let subtitle = "Network MVP Build";

    let title_size = 72.0;
    let subtitle_size = 26.0;

    let title_dims = measure_text(title, None, title_size as u16, 1.0);
    let subtitle_dims = measure_text(subtitle, None, subtitle_size as u16, 1.0);

    draw_text(
        title,
        screen_width() * 0.5 - title_dims.width * 0.5,
        screen_height() * 0.25,
        title_size,
        WHITE,
    );

    draw_text(
        subtitle,
        screen_width() * 0.5 - subtitle_dims.width * 0.5,
        screen_height() * 0.25 + 42.0,
        subtitle_size,
        GRAY,
    );
}

fn draw_menu_button(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    text: &str,
) -> bool {
    let rect = Rect::new(x, y, width, height);

    let (mouse_x, mouse_y) = mouse_position();
    let mouse = vec2(mouse_x, mouse_y);

    let hovered = rect.contains(mouse);
    let clicked = hovered && is_mouse_button_pressed(MouseButton::Left);

    let bg = if hovered {
        Color::new(0.24, 0.34, 0.52, 1.0)
    } else {
        Color::new(0.16, 0.22, 0.34, 1.0)
    };

    draw_rectangle(rect.x, rect.y, rect.w, rect.h, bg);
    draw_rectangle_lines(rect.x, rect.y, rect.w, rect.h, 3.0, WHITE);

    let text_size = 28.0;
    let dims = measure_text(text, None, text_size as u16, 1.0);

    draw_text(
        text,
        rect.x + rect.w * 0.5 - dims.width * 0.5,
        rect.y + rect.h * 0.5 + dims.height * 0.35,
        text_size,
        WHITE,
    );

    clicked
}

fn update_and_render_join_overlay(
    main_menu_state: &mut MainMenuState,
) -> MainMenuOutcome {
    update_join_code_input(main_menu_state);
    render_join_code_overlay(main_menu_state);

    if is_key_pressed(KeyCode::Escape) {
        main_menu_state.close_join_overlay();
        return MainMenuOutcome::Continue;
    }

    if is_key_pressed(KeyCode::Enter) {
        let room_code = main_menu_state.join_code_input.trim().to_string();

        if !room_code.is_empty() {
            main_menu_state.close_join_overlay();

            return MainMenuOutcome::JoinGame {
                room_code,
            };
        }

        main_menu_state.set_status_message("Enter a room code before joining.");
    }

    MainMenuOutcome::Continue
}

fn update_join_code_input(main_menu_state: &mut MainMenuState) {
    while let Some(character) = get_char_pressed() {
        if main_menu_state.join_code_input.len() >= 12 {
            continue;
        }

        if character.is_ascii_alphanumeric() {
            main_menu_state
                .join_code_input
                .push(character.to_ascii_uppercase());
        }
    }

    if is_key_pressed(KeyCode::Backspace) {
        main_menu_state.join_code_input.pop();
    }
}

fn render_join_code_overlay(main_menu_state: &MainMenuState) {
    set_default_camera();

    draw_rectangle(
        0.0,
        0.0,
        screen_width(),
        screen_height(),
        Color::new(0.0, 0.0, 0.0, 0.62),
    );

    let panel_w = 560.0;
    let panel_h = 300.0;
    let panel_x = screen_width() * 0.5 - panel_w * 0.5;
    let panel_y = screen_height() * 0.5 - panel_h * 0.5;

    draw_rectangle(
        panel_x,
        panel_y,
        panel_w,
        panel_h,
        Color::new(0.10, 0.10, 0.14, 0.98),
    );

    draw_rectangle_lines(panel_x, panel_y, panel_w, panel_h, 3.0, GRAY);

    let title = "Join Game";
    let title_size = 38.0;
    let title_dims = measure_text(title, None, title_size as u16, 1.0);

    draw_text(
        title,
        panel_x + panel_w * 0.5 - title_dims.width * 0.5,
        panel_y + 58.0,
        title_size,
        WHITE,
    );

    draw_text(
        "Enter room code",
        panel_x + 48.0,
        panel_y + 112.0,
        22.0,
        LIGHTGRAY,
    );

    let input_x = panel_x + 48.0;
    let input_y = panel_y + 132.0;
    let input_w = panel_w - 96.0;
    let input_h = 58.0;

    draw_rectangle(
        input_x,
        input_y,
        input_w,
        input_h,
        Color::new(0.04, 0.04, 0.07, 1.0),
    );

    draw_rectangle_lines(input_x, input_y, input_w, input_h, 2.0, WHITE);

    let input_text = if main_menu_state.join_code_input.is_empty() {
        "ABC123"
    } else {
        main_menu_state.join_code_input.as_str()
    };

    let input_color = if main_menu_state.join_code_input.is_empty() {
        DARKGRAY
    } else {
        WHITE
    };

    draw_text(
        input_text,
        input_x + 18.0,
        input_y + 38.0,
        30.0,
        input_color,
    );

    draw_text(
        "ENTER: Join  |  ESC: Cancel  |  BACKSPACE: Delete",
        panel_x + 48.0,
        panel_y + 224.0,
        20.0,
        GRAY,
    );

    draw_text(
        "Transport is wired in the next MP1 tranche.",
        panel_x + 48.0,
        panel_y + 254.0,
        18.0,
        DARKGRAY,
    );
}

fn draw_status_message(main_menu_state: &MainMenuState) {
    let Some(message) = &main_menu_state.status_message else {
        return;
    };

    let size = 20.0;
    let dims = measure_text(message, None, size as u16, 1.0);

    draw_text(
        message,
        screen_width() * 0.5 - dims.width * 0.5,
        screen_height() * 0.50 + 242.0,
        size,
        YELLOW,
    );
}

fn draw_footer() {
    let text = "ENTER: Host  |  F10: Settings";
    let size = 18.0;
    let dims = measure_text(text, None, size as u16, 1.0);

    draw_text(
        text,
        screen_width() * 0.5 - dims.width * 0.5,
        screen_height() - 34.0,
        size,
        DARKGRAY,
    );
}
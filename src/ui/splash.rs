use macroquad::prelude::*;

/// Render the BODY REPORTED fullscreen splash overlay.
///
/// Called when MatchState is BodyReported.
/// Draws a darkened screen with centered title and countdown timer.
///
/// # Arguments
/// * `timer_remaining` — seconds remaining before Meeting starts
pub fn render_body_reported_overlay(timer_remaining: f32) {
    set_default_camera();

    // 1. Fullscreen dark overlay (60% opacity black)
    let w = screen_width();
    let h = screen_height();
    draw_rectangle(0.0, 0.0, w, h, Color::new(0.0, 0.0, 0.0, 0.6));

    // 2. Centered title text — "BODY REPORTED"
    let title = "BODY REPORTED";
    let title_size = 64.0;
    let title_dims = measure_text(title, None, title_size as u16, 1.0);
    let title_x = (w - title_dims.width) / 2.0;
    let title_y = h / 2.0 - title_dims.height / 2.0 - 30.0;
    draw_text(title, title_x, title_y, title_size, WHITE);

    // 3. Countdown timer — ceil to nearest integer
    let countdown = timer_remaining.ceil() as i32;
    let countdown_text = format!("{}", countdown);
    let countdown_size = 48.0;
    let countdown_dims = measure_text(&countdown_text, None, countdown_size as u16, 1.0);
    let countdown_x = (w - countdown_dims.width) / 2.0;
    let countdown_y = h / 2.0 + 30.0;
    draw_text(&countdown_text, countdown_x, countdown_y, countdown_size, YELLOW);
}

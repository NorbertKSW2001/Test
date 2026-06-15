use macroquad::prelude::*;

#[derive(Debug)]
pub struct HoldTask {
    pub object_id: String,
    pub name: String,
    pub progress: f32,
    pub completed: bool,
}

impl HoldTask {
    pub fn new(object_id: &str, task_type: &str) -> Self {
        Self {
            object_id: object_id.to_string(),
            name: task_type.to_string(),
            progress: 0.0,
            completed: false,
        }
    }

    pub fn update(&mut self) {
        let dt = get_frame_time();

        if is_key_down(KeyCode::Space) || is_mouse_button_down(MouseButton::Left) {
            self.progress += 60.0 * dt;
        } else {
            self.progress -= 80.0 * dt;
        }

        self.progress = self.progress.clamp(0.0, 100.0);

        if self.progress >= 100.0 {
            self.completed = true;
        }
    }

    pub fn draw(&self) {
        set_default_camera();

        let sw = screen_width();
        let sh = screen_height();

        draw_rectangle(0.0, 0.0, sw, sh, Color::new(0.0, 0.0, 0.0, 0.6));

        let panel_w = sw * 0.7;
        let panel_h = sh * 0.7;
        let panel_x = (sw - panel_w) / 2.0;
        let panel_y = (sh - panel_h) / 2.0;

        draw_rectangle(panel_x, panel_y, panel_w, panel_h, DARKGRAY);
        draw_rectangle_lines(panel_x, panel_y, panel_w, panel_h, 4.0, LIGHTGRAY);

        let text = format!("Activity: {}", self.name);
        draw_text(&text, panel_x + 40.0, panel_y + 60.0, 40.0, WHITE);

        draw_text(
            "HOLD [SPACE] OR [CLICK] TO COMPLETE",
            panel_x + 40.0,
            panel_y + 120.0,
            30.0,
            YELLOW,
        );

        let bar_w = panel_w * 0.8;
        let bar_h = 50.0;
        let bar_x = panel_x + (panel_w - bar_w) / 2.0;
        let bar_y = panel_y + panel_h / 2.0;

        draw_rectangle(bar_x, bar_y, bar_w, bar_h, BLACK);

        let fill_w = (self.progress / 100.0) * bar_w;
        draw_rectangle(bar_x, bar_y, fill_w, bar_h, GREEN);

        draw_rectangle_lines(bar_x, bar_y, bar_w, bar_h, 2.0, WHITE);
    }
}
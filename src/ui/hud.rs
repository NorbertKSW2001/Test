use macroquad::prelude::*;

use crate::entities::player::Player;
use crate::map::loader::Interactable;
use crate::systems::interaction_channel::InteractionChannel;
use crate::systems::interaction_slot::InteractionSlots;
use crate::tasks::manager::TaskManager;

fn uppercase_first(s: &str) -> String {
    let mut c = s.chars();

    match c.next() {
        None => String::new(),
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
    }
}

pub fn render_task_list(task_manager: &mut TaskManager) {
    set_default_camera();

    let pad = 20.0;
    let title = format!(
        "Tasks (Lists Completed: {})",
        task_manager.lists_completed
    );

    draw_text(&title, pad, pad + 20.0, 30.0, WHITE);

    let mut y_offset = pad + 60.0;
    let font_size = 24.0;

    let (mouse_x, mouse_y) = mouse_position();
    let mouse_clicked = is_mouse_button_pressed(MouseButton::Left);

    let mut new_selection = task_manager.selected_task_id.clone();

    for task in &task_manager.active_tasks {
        let status = if task.is_completed { "[X]" } else { "[-]" };
        let display_name = uppercase_first(&task.task_type);
        let text = format!("{} {}", status, display_name);

        let text_dims = measure_text(&text, None, font_size as u16, 1.0);

        let rect_x = pad;
        let rect_y = y_offset - text_dims.offset_y;
        let rect_w = text_dims.width;
        let rect_h = text_dims.height;

        let is_hovered = mouse_x >= rect_x
            && mouse_x <= rect_x + rect_w
            && mouse_y >= rect_y
            && mouse_y <= rect_y + rect_h;

        if is_hovered && mouse_clicked && !task.is_completed {
            if task_manager.selected_task_id.as_deref() == Some(&task.object_id) {
                new_selection = None;
            } else {
                new_selection = Some(task.object_id.clone());
            }
        }

        let color = if task.is_completed {
            DARKGRAY
        } else if task_manager.selected_task_id.as_deref() == Some(&task.object_id) {
            YELLOW
        } else if is_hovered {
            LIGHTGRAY
        } else {
            WHITE
        };

        draw_text(&text, pad, y_offset, font_size, color);

        y_offset += 30.0;
    }

    task_manager.selected_task_id = new_selection;
}

pub fn render_interaction_prompt(interactable: &Interactable) {
    set_default_camera();

    let prompt_w = 280.0;
    let prompt_h = 50.0;
    let padding = 20.0;

    let box_x = screen_width() - prompt_w - padding;
    let box_y = screen_height() - prompt_h - padding;

    draw_rectangle(
        box_x,
        box_y,
        prompt_w,
        prompt_h,
        Color::new(0.1, 0.1, 0.1, 0.8),
    );

    draw_rectangle_lines(box_x, box_y, prompt_w, prompt_h, 2.0, GREEN);

    let display_type = uppercase_first(&interactable.int_type);
    let text = format!("Press [E] to {}", display_type);

    draw_text(&text, box_x + 15.0, box_y + 32.0, 24.0, WHITE);
}

fn faction_display(faction: crate::entities::role::Faction) -> &'static str {
    match faction {
        crate::entities::role::Faction::Robot => "Robot",
        crate::entities::role::Faction::Threat => "Threat",
    }
}

pub fn render_player_info(player: &Player) {
    set_default_camera();

    let pad = 10.0;
    let font_size = 24.0;

    let y_start = screen_height() - 80.0 - pad;

    let role_text = format!("ROLE: {}", player.role.kind.display_name());
    draw_text(&role_text, pad, y_start, font_size, WHITE);

    let faction_text = format!("FACTION: {}", faction_display(player.role.faction));
    draw_text(&faction_text, pad, y_start + 30.0, font_size, WHITE);
}

fn active_slot_color(channel: InteractionChannel) -> Color {
    match channel {
        InteractionChannel::Utility => GREEN,
        InteractionChannel::Report => RED,
        InteractionChannel::Faction => YELLOW,
        InteractionChannel::Role => BLUE,
    }
}

fn slot_label(channel: InteractionChannel) -> &'static str {
    match channel {
        InteractionChannel::Utility => "[E]",
        InteractionChannel::Report => "[Q]",
        InteractionChannel::Faction => "[CTRL]",
        InteractionChannel::Role => "[SHIFT]",
    }
}

fn slot_name(channel: InteractionChannel) -> &'static str {
    match channel {
        InteractionChannel::Utility => "Utility",
        InteractionChannel::Report => "Report",
        InteractionChannel::Faction => "Faction",
        InteractionChannel::Role => "Role",
    }
}

pub fn render_interaction_slots_hud(slots: &InteractionSlots) {
    set_default_camera();

    let screen_w = screen_width();
    let screen_h = screen_height();

    let slot_hud_x = screen_w - 250.0;
    let slot_hud_y = screen_h - 180.0;

    let font_size = 22.0;
    let line_spacing = 32.0;
    let padding = 15.0;

    let slot_pairs = [
        ("utility", &slots.utility),
        ("report", &slots.report),
        ("faction", &slots.faction),
        ("role", &slots.role),
    ];

    for (i, (_key, slot)) in slot_pairs.iter().enumerate() {
        let y = slot_hud_y + (i as f32) * line_spacing;

        let is_active = slot.is_available();

        let color = if is_active {
            active_slot_color(slot.channel)
        } else {
            Color::new(0.5, 0.5, 0.5, 0.5)
        };

        let status_text = if is_active { "Active" } else { "Empty" };

        let label = slot_label(slot.channel);
        let name = slot_name(slot.channel);
        let display_text = format!("{} {} : {}", label, name, status_text);

        draw_text(
            &display_text,
            slot_hud_x + padding,
            y,
            font_size,
            color,
        );
    }
}
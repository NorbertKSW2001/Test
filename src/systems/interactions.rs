use crate::map::loader::Interactable;
use crate::map::grid::GameGrid;
use macroquad::prelude::*;
use crate::tasks::manager::TaskManager;

pub fn get_nearby_interactable<'a>(
    player_x: f32, 
    player_y: f32, 
    interactables: &'a [Interactable],
    grid: &GameGrid,
    task_manager: &TaskManager,
) -> Option<&'a Interactable> {
    let interaction_radius = 1.5; 
    let mut closest_item = None;
    let mut min_dist = f32::MAX;

    // Center offset for the player character
    let p_center_x = player_x + 0.4;
    let p_center_y = player_y + 0.4;

    for item in interactables {
        if !item.active || !task_manager.is_task_active(&item.id) { 
            continue; 
        }

        // 1. Find the closest point on the interactable's bounding box to the player
        let closest_x = p_center_x.clamp(item.x, item.x + item.width);
        let closest_y = p_center_y.clamp(item.y, item.y + item.height);

        // 2. Calculate distance to that point
        let dx = p_center_x - closest_x;
        let dy = p_center_y - closest_y;
        let dist = (dx * dx + dy * dy).sqrt();

        // 3. Distance threshold check
        if dist <= interaction_radius && dist < min_dist {
            
            // 4. Line of Sight Check: Can the player actually see/reach this point?
            let mut path_blocked = false;
            let steps = (dist * 3.0).ceil() as i32; // Higher multiplier for precise edge checks
            
            for i in 1..steps {
                let t = i as f32 / steps as f32;
                // Interpolate along the ray from player center to the closest object point
                let check_x = p_center_x + (closest_x - p_center_x) * t;
                let check_y = p_center_y + (closest_y - p_center_y) * t;

                if grid.is_opaque(check_x as usize, check_y as usize) {
                    path_blocked = true;
                    break;
                }
            }

            if !path_blocked {
                min_dist = dist;
                closest_item = Some(item);
            }
        }
    }

    closest_item
}
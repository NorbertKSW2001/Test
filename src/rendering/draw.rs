use macroquad::prelude::*;

const CYAN: Color = Color::new(0.0, 1.0, 1.0, 1.0);

use crate::entities::corpse::Corpse;
use crate::entities::entity_manager::EntityManager;
use crate::entities::id::EntityId;
use crate::entities::player::Player;
use crate::map::grid::GameGrid;
use crate::map::loader::MapData;
use crate::rendering::continuous_fov::{
    self,
    VisibilityGeometry,
    DEFAULT_VISION_RADIUS,
};
use crate::systems::navigation::{draw_task_compass, NavCacheDebugData};
use crate::systems::visibility::VisibleEntity;

// Debug toggles.
//
// This preserves your existing static-mut pattern for plug-and-play compatibility
// with the current navigation debug implementation.
static mut DEBUG_NAVIGATION_PATHS: bool = false;
static mut DEBUG_CONTINUOUS_FOV: bool = false;
static mut USE_CONTINUOUS_FOV_VISUALS: bool = true;
static mut USE_CONTINUOUS_ENTITY_VISIBILITY: bool = true;

/// Toggle the navigation path debug visualization on/off.
pub fn toggle_navigation_debug() {
    unsafe {
        DEBUG_NAVIGATION_PATHS = !DEBUG_NAVIGATION_PATHS;
    }
}

/// Check if navigation path debugging is enabled.
pub fn is_navigation_debug_enabled() -> bool {
    unsafe { DEBUG_NAVIGATION_PATHS }
}

/// Toggle continuous FOV geometry/polygon debug visualization.
pub fn toggle_continuous_fov_debug() {
    unsafe {
        DEBUG_CONTINUOUS_FOV = !DEBUG_CONTINUOUS_FOV;
    }
}

pub fn is_continuous_fov_debug_enabled() -> bool {
    unsafe { DEBUG_CONTINUOUS_FOV }
}

/// Toggle whether the visual map lighting uses the continuous FOV polygon.
///
/// If false, rendering falls back to the legacy tile FOV lighting path.
pub fn toggle_continuous_fov_visuals() {
    unsafe {
        USE_CONTINUOUS_FOV_VISUALS = !USE_CONTINUOUS_FOV_VISUALS;
    }
}

pub fn use_continuous_fov_visuals() -> bool {
    unsafe { USE_CONTINUOUS_FOV_VISUALS }
}

/// Toggle whether entity/corpse visibility uses continuous FOV.
///
/// If false, entity visibility falls back to the legacy tile FOV path.
pub fn toggle_continuous_entity_visibility() {
    unsafe {
        USE_CONTINUOUS_ENTITY_VISIBILITY = !USE_CONTINUOUS_ENTITY_VISIBILITY;
    }
}

pub fn use_continuous_entity_visibility() -> bool {
    unsafe { USE_CONTINUOUS_ENTITY_VISIBILITY }
}

fn get_nav_cache_for_render(player: &Player) -> Option<NavCacheDebugData> {
    player.task_manager.nav_cache.as_ref().map(|cache| cache.into())
}

/// Draw all corpses from an iterator of references.
pub fn draw_corpses<'a>(corpses: impl Iterator<Item = &'a Corpse>, tile_size: f32) {
    for corpse in corpses {
        corpse.draw(tile_size);
    }
}

fn player_center(player: &Player) -> Vec2 {
    vec2(
        player.x + player.size * 0.5,
        player.y + player.size * 0.5,
    )
}

/// Render the game frame.
///
/// This version supports both:
/// - legacy tile-based visual FOV
/// - continuous CPU-side polygon visual FOV
///
/// Entity visibility can also be toggled between legacy and continuous modes.
pub fn render_frame(
    map_data: &MapData,
    entity_manager: &EntityManager,
    local_player_id: EntityId,
    grid: &GameGrid,
    visibility_geometry: &VisibilityGeometry,
) {
    let player = entity_manager
        .local_player(local_player_id)
        .expect("Local player must exist");

    clear_background(BLACK);

    // 1. Calculate culling bounds.
    let screen_width_world = 25.0;
    let aspect_ratio = screen_height() / screen_width();
    let screen_height_world = screen_width_world * aspect_ratio;

    let buffer = 1;

    let min_x = ((player.x - screen_width_world / 2.0).floor() as i32 - buffer)
        .max(0) as usize;

    let max_x = ((player.x + screen_width_world / 2.0).ceil() as i32 + buffer)
        .min(grid.width as i32) as usize;

    let min_y = ((player.y - screen_height_world / 2.0).floor() as i32 - buffer)
        .max(0) as usize;

    let max_y = ((player.y + screen_height_world / 2.0).ceil() as i32 + buffer)
        .min(grid.height as i32) as usize;

    let observer_center = player_center(player);

    let continuous_visuals = use_continuous_fov_visuals();

    let visibility_polygon = continuous_fov::compute_visibility_polygon(
        observer_center,
        DEFAULT_VISION_RADIUS,
        visibility_geometry,
    );

    let apply_fov = |color: Color, is_lit: bool| -> Color {
        if is_lit {
            color
        } else {
            Color::new(color.r * 0.4, color.g * 0.4, color.b * 0.4, color.a)
        }
    };

    // Pass 1: Environment.
    //
    // In continuous visual mode, draw the world dimmed by default, then draw the
    // visibility polygon as a light overlay. In legacy mode, retain per-tile FOV.
    for y in min_y..max_y {
        for x in min_x..max_x {
            let world_x = x as f32 * map_data.tile_size;
            let world_y = y as f32 * map_data.tile_size;

            let is_lit = if continuous_visuals {
                false
            } else {
                crate::rendering::fov::is_in_fov(
                    x,
                    y,
                    observer_center.x,
                    observer_center.y,
                    grid,
                )
            };

            let base_color = if grid.is_walkable(x, y) {
                DARKGRAY
            } else {
                BLACK
            };

            draw_rectangle(
                world_x,
                world_y,
                map_data.tile_size,
                map_data.tile_size,
                apply_fov(base_color, is_lit),
            );
        }
    }

    // Pass 2: Static Objects.
    for obj in &map_data.objects {
        let ox = obj.x as usize;
        let oy = obj.y as usize;

        if ox >= min_x && ox < max_x && oy >= min_y && oy < max_y {
            let is_lit = if continuous_visuals {
                false
            } else {
                crate::rendering::fov::is_in_fov(
                    ox,
                    oy,
                    observer_center.x,
                    observer_center.y,
                    grid,
                )
            };

            draw_rectangle(
                obj.x * map_data.tile_size,
                obj.y * map_data.tile_size,
                obj.width * map_data.tile_size,
                obj.height * map_data.tile_size,
                apply_fov(BROWN, is_lit),
            );
        }
    }

    // Pass 3: Interactables.
    for obj in &map_data.interactables {
        let ox = obj.x as usize;
        let oy = obj.y as usize;

        if ox >= min_x && ox < max_x && oy >= min_y && oy < max_y {
            let is_lit = if continuous_visuals {
                false
            } else {
                crate::rendering::fov::is_in_fov(
                    ox,
                    oy,
                    observer_center.x,
                    observer_center.y,
                    grid,
                )
            };

            draw_rectangle(
                obj.x * map_data.tile_size,
                obj.y * map_data.tile_size,
                obj.width * map_data.tile_size,
                obj.height * map_data.tile_size,
                apply_fov(GREEN, is_lit),
            );
        }
    }

    // Pass 4: Continuous FOV visual overlay.
    //
    // This is intentionally conservative: the world remains dim outside FOV and
    // the polygon adds light on top. This avoids needing a shader/mask pass.
    if continuous_visuals {
        continuous_fov::draw_visibility_polygon_fill(
            &visibility_polygon,
            map_data.tile_size,
            Color::new(0.55, 0.55, 0.55, 0.35),
        );
    }

    // Pass 5: Entities.
    let visible_entities = if use_continuous_entity_visibility() {
        crate::systems::visibility::collect_visible_entities_continuous(
            player,
            entity_manager,
            visibility_geometry,
            local_player_id,
        )
    } else {
        crate::systems::visibility::collect_visible_entities(
            player,
            entity_manager,
            grid,
            local_player_id,
        )
    };

    for entity in visible_entities {
        match entity {
            VisibleEntity::Player(p) => {
                p.draw(map_data.tile_size);
            }
            VisibleEntity::Corpse(corpse) => {
                corpse.draw(map_data.tile_size);
            }
            VisibleEntity::Ghost(p) => {
                let mut ghost_color = p.color;
                ghost_color.a = 0.5;

                draw_rectangle(
                    p.x * map_data.tile_size,
                    p.y * map_data.tile_size,
                    p.size * map_data.tile_size,
                    p.size * map_data.tile_size,
                    ghost_color,
                );
            }
        }
    }

    // Pass 6: Continuous FOV debug overlay.
    if is_continuous_fov_debug_enabled() {
        continuous_fov::draw_visibility_geometry_debug(
            visibility_geometry,
            map_data.tile_size,
        );

        continuous_fov::draw_visibility_polygon_debug(
            &visibility_polygon,
            map_data.tile_size,
        );

        let stats_text = format!(
            "FOV seg={} vert={} cand_seg={} cand_vert={} rays={} pts={}",
            visibility_polygon.stats.total_segments,
            visibility_polygon.stats.total_vertices,
            visibility_polygon.stats.candidate_segments,
            visibility_polygon.stats.candidate_vertices,
            visibility_polygon.stats.rays_cast,
            visibility_polygon.stats.polygon_points,
        );

        set_default_camera();

        draw_text(
            &stats_text,
            10.0,
            20.0,
            18.0,
            YELLOW,
        );

        crate::rendering::camera::setup_camera(
            entity_manager,
            local_player_id,
            map_data,
        );
    }

    // Pass 7: Navigation debug / compass.
    let has_nav_cache = player.task_manager.nav_cache.is_some();

    if is_navigation_debug_enabled() && has_nav_cache {
        draw_navigation_debug(
            player.x,
            player.y,
            &get_nav_cache_for_render(player).unwrap(),
            map_data,
        );
    } else if let Some(_) = get_nav_cache_for_render(player) {
        draw_task_compass(
            player,
            &player.task_manager,
            &map_data.interactables,
            map_data,
        );
    }
}

/// Draw debug visualization of navigation path waypoints and connections.
fn draw_navigation_debug(
    player_x: f32,
    player_y: f32,
    nav_cache: &NavCacheDebugData,
    map_data: &MapData,
) {
    if nav_cache.waypoints.is_empty() {
        draw_text("No path waypoints", 10.0, 30.0, 20.0, RED);
        return;
    }

    let ts = map_data.tile_size;

    for i in 1..nav_cache.waypoints.len() {
        let prev_wp = nav_cache.waypoints[i - 1];
        let curr_wp = nav_cache.waypoints[i];

        let x0 = prev_wp.0 as f32 * ts + ts / 2.0;
        let y0 = prev_wp.1 as f32 * ts + ts / 2.0;
        let x1 = curr_wp.0 as f32 * ts + ts / 2.0;
        let y1 = curr_wp.1 as f32 * ts + ts / 2.0;

        draw_line(
            x0,
            y0,
            x1,
            y1,
            2.0,
            Color::new(0.0, 0.5, 1.0, 0.6),
        );
    }

    let is_corner = |tile: (usize, usize)| -> bool {
        if nav_cache.waypoints.len() < 3 {
            return false;
        }

        let idx = match nav_cache.waypoints.iter().position(|&wp| wp == tile) {
            Some(i) => i,
            None => return false,
        };

        if idx == 0 || idx == nav_cache.waypoints.len() - 1 {
            return true;
        }

        let prev = nav_cache.waypoints[idx - 1];
        let curr = tile;
        let next = nav_cache.waypoints[idx + 1];

        let dir_prev_x = curr.0 as f32 - prev.0 as f32;
        let dir_prev_y = curr.1 as f32 - prev.1 as f32;
        let dir_curr_x = next.0 as f32 - curr.0 as f32;
        let dir_curr_y = next.1 as f32 - curr.1 as f32;

        let len_prev = (dir_prev_x * dir_prev_x + dir_prev_y * dir_prev_y).sqrt();
        let len_curr = (dir_curr_x * dir_curr_x + dir_curr_y * dir_curr_y).sqrt();

        if len_prev > 0.01 && len_curr > 0.01 {
            let norm_prev_x = dir_prev_x / len_prev;
            let norm_prev_y = dir_prev_y / len_prev;
            let norm_curr_x = dir_curr_x / len_curr;
            let norm_curr_y = dir_curr_y / len_curr;

            let dot = norm_prev_x * norm_curr_x + norm_prev_y * norm_curr_y;

            return dot.clamp(-1.0, 1.0).acos() > 45.0_f32.to_radians();
        }

        false
    };

    for i in 0..nav_cache.waypoints.len() {
        let wp = nav_cache.waypoints[i];

        let x = wp.0 as f32 * ts + ts / 2.0;
        let y = wp.1 as f32 * ts + ts / 2.0;

        if is_corner(wp) {
            draw_circle(x, y, ts * 0.25, RED);
            draw_circle_lines(x, y, ts * 0.3, 0.05, WHITE);
        } else {
            draw_circle(x, y, ts * 0.25, GREEN);
            draw_circle_lines(x, y, ts * 0.3, 0.05, GRAY);
        }

        draw_text(
            &format!("{}", i),
            x - ts * 0.25,
            y + ts * 0.35,
            ts * 0.15,
            WHITE,
        );
    }

    let dest_x = nav_cache.destination_tile.0 as f32 * ts + ts / 2.0;
    let dest_y = nav_cache.destination_tile.1 as f32 * ts + ts / 2.0;

    draw_line(
        dest_x - ts * 0.4,
        dest_y,
        dest_x + ts * 0.4,
        dest_y,
        2.0,
        YELLOW,
    );

    draw_line(
        dest_x,
        dest_y - ts * 0.4,
        dest_x,
        dest_y + ts * 0.4,
        2.0,
        YELLOW,
    );

    let px = player_x * ts;
    let py = player_y * ts;

    draw_circle(px, py, ts * 0.15, CYAN);

    draw_text(
        "P",
        px - ts * 0.1,
        py + ts * 0.1,
        ts * 0.15,
        WHITE,
    );

    let legend_y = 20.0;

    draw_text("[NAV DEBUG]", 10.0, legend_y, 24.0, YELLOW);

    draw_circle(35.0, legend_y + 20.0, 5.0, RED);
    draw_text("Corner", 50.0, legend_y + 25.0, 14.0, WHITE);

    draw_circle(35.0, legend_y + 40.0, 5.0, GREEN);
    draw_text("Regular", 50.0, legend_y + 45.0, 14.0, WHITE);

    let target_x = 35.0;
    let target_y = legend_y + 60.0;

    draw_line(
        target_x - 8.0,
        target_y,
        target_x + 8.0,
        target_y,
        1.5,
        YELLOW,
    );

    draw_line(
        target_x,
        target_y - 8.0,
        target_x,
        target_y + 8.0,
        1.5,
        YELLOW,
    );

    draw_text("Target", 50.0, legend_y + 65.0, 14.0, WHITE);

    draw_circle(35.0, legend_y + 80.0, 5.0, CYAN);
    draw_text("Player", 50.0, legend_y + 85.0, 14.0, WHITE);

    draw_text(
        &format!("Target: {}", nav_cache.active_target_id),
        200.0,
        legend_y,
        18.0,
        YELLOW,
    );

    draw_text(
        &format!(
            "Waypoints: {}",
            nav_cache.waypoints.len(),
        ),
        200.0,
        legend_y + 25.0,
        16.0,
        WHITE,
    );

    draw_text(
        &format!("Destination: {:?}", nav_cache.destination_tile),
        200.0,
        legend_y + 48.0,
        14.0,
        CYAN,
    );
}
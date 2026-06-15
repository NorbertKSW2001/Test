use macroquad::math::vec2;
use macroquad::prelude::*;
use crate::entities::player::Player;
use crate::tasks::manager::TaskManager;
use crate::map::grid::GameGrid;
use crate::map::loader::{Interactable, MapData};


/// Represents a corner waypoint in the navigation path where direction changes.
#[derive(Debug, Clone, Copy)]
pub struct CornerWaypoint {
    tile: (usize, usize),
    index_in_path: usize,  // Original position in waypoints array for blending calculations
}

#[derive(Debug, Clone)]
pub struct CompassState {
    pub current_angle: f32,
    pub angular_velocity: f32,
}

impl Default for CompassState {
    fn default() -> Self {
        Self {
            current_angle: 0.0,
            angular_velocity: 0.0,
        }
    }
}

impl CornerWaypoint {
    /// Detect corners by finding waypoints where the path direction changes.
    pub fn detect_corners(waypoints: &[(usize, usize)]) -> Vec<CornerWaypoint> {
        if waypoints.len() < 2 {
            return vec![];
        }

        let mut corners = Vec::new();
        
        // Always include the first waypoint as a starting corner reference
        corners.push(CornerWaypoint {
            tile: waypoints[0],
            index_in_path: 0,
        });

        for i in 1..waypoints.len() - 1 {
            let prev = waypoints[i - 1];
            let curr = waypoints[i];
            let next = waypoints[i + 1];

            // Calculate direction vectors (as normalized integers to avoid float issues)
            let dir_prev_x = if curr.0 > prev.0 { 1 } else if curr.0 < prev.0 { -1 } else { 0 };
            let dir_prev_y = if curr.1 > prev.1 { 1 } else if curr.1 < prev.1 { -1 } else { 0 };

            let dir_curr_x = if next.0 > curr.0 { 1 } else if next.0 < curr.0 { -1 } else { 0 };
            let dir_curr_y = if next.1 > curr.1 { 1 } else if next.1 < curr.1 { -1 } else { 0 };

            let continuing_straight = dir_prev_x == dir_curr_x && dir_prev_y == dir_curr_y;

            if !continuing_straight {
                corners.push(CornerWaypoint {
                    tile: curr,
                    index_in_path: i,
                });
            }
        }

        // Always include the last waypoint as a final corner (destination)
        if let Some(&last_wp) = waypoints.last() {
            corners.push(CornerWaypoint {
                tile: last_wp,
                index_in_path: waypoints.len() - 1,
            });
        }

        corners
    }
}

/// Represents a merged tight-corner group for handling quick successive turns.
#[derive(Debug, Clone)]
struct TightCornerGroup {
    start_corner_idx: usize,      
    end_corner_idx: usize,        
    combined_target_tile: (usize, usize), 
}

/// Detects groups of corners that are close together (< 2 tiles apart).
fn detect_tight_corner_groups(_corners: &[CornerWaypoint]) -> Vec<TightCornerGroup> {
    if _corners.len() < 2 {
        return vec![];
    }

    let mut groups = Vec::new();
    let mut current_group_start = 0;

    for i in 1.._corners.len() {
        let prev_corner = &_corners[i - 1];
        let curr_corner = &_corners[i];
        
        let dist_tiles = ((curr_corner.tile.0 as isize - prev_corner.tile.0 as isize).abs() +
                          (curr_corner.tile.1 as isize - prev_corner.tile.1 as isize).abs()) as usize;

        if dist_tiles < 2 {
            continue; 
        } else {
            groups.push(TightCornerGroup {
                start_corner_idx: current_group_start,
                end_corner_idx: i - 1,
                combined_target_tile: _corners[i - 1].tile,
            });
            current_group_start = i;
        }
    }

    if current_group_start < _corners.len() {
        groups.push(TightCornerGroup {
            start_corner_idx: current_group_start,
            end_corner_idx: _corners.len() - 1,
            combined_target_tile: _corners[_corners.len() - 1].tile,
        });
    }

    groups
}

/// Physics-based angular velocity for smooth arrow rotation.
#[derive(Debug, Clone, Copy)]
struct ArrowRotationState {
    target_angle: f32,            
    current_rotation_offset: f32, 
}

impl Default for ArrowRotationState {
    fn default() -> Self {
        Self {
            target_angle: 0.0,
            current_rotation_offset: 0.0,
        }
    }
}

const ROTATION_ACCELERATION: f32 = 0.15;      
const MAX_ROTATION_SPEED: f32 = 0.4;          
const DAMPING_FACTOR: f32 = 0.85;             

/// Update arrow rotation state with physics-based acceleration/deceleration toward target angle.
fn update_arrow_rotation(
    current_state: ArrowRotationState,
    new_target_angle: f32,
) -> ArrowRotationState {
    let mut diff = new_target_angle - current_state.target_angle;
    
    while diff > std::f32::consts::PI {
        diff -= 2.0 * std::f32::consts::PI;
    }
    while diff < -std::f32::consts::PI {
        diff += 2.0 * std::f32::consts::PI;
    }

    let desired_acceleration = diff * ROTATION_ACCELERATION;
    let new_velocity = current_state.current_rotation_offset + desired_acceleration;
    let damped_velocity = new_velocity * DAMPING_FACTOR;
    let clamped_velocity = damped_velocity.clamp(-MAX_ROTATION_SPEED, MAX_ROTATION_SPEED);

    ArrowRotationState {
        target_angle: new_target_angle,
        current_rotation_offset: clamped_velocity,
    }
}

const LOOKAHEAD_TILES: usize = 4;

fn get_player_center(player: &Player) -> (f32, f32) {
    (
        player.x + player.size * 0.5,
        player.y + player.size * 0.5,
    )
}

fn get_smoothed_target(
    p_x: f32,
    p_y: f32,
    cache: &NavigationCache,
) -> Option<(f32, f32)> {
    if cache.waypoints.is_empty() {
        return None;
    }

    let mut nearest_index = 0;
    let mut nearest_dist = f32::MAX;

    for (i, wp) in cache.waypoints.iter().enumerate() {
        let dx = wp.0 as f32 + 0.5 - p_x;
        let dy = wp.1 as f32 + 0.5 - p_y;

        let dist = dx * dx + dy * dy;

        if dist < nearest_dist {
            nearest_dist = dist;
            nearest_index = i;
        }
    }

    let corners = CornerWaypoint::detect_corners(&cache.waypoints);

    for corner in &corners {
        if corner.index_in_path > nearest_index {
            return Some((
                corner.tile.0 as f32 + 0.5,
                corner.tile.1 as f32 + 0.5,
            ));
        }
    }

    corners.last().map(|corner| {
        (
            corner.tile.0 as f32 + 0.5,
            corner.tile.1 as f32 + 0.5,
        )
    })
}

fn get_lookahead_target(p_x: f32, p_y: f32, waypoints: &[(usize, usize)], lookahead_distance: f32) -> Option<(f32, f32)> {
    if waypoints.is_empty() {
        return None;
    }

    let player_pos = vec2(p_x, p_y);
    let mut accumulated_distance: f32 = 0.0;
    
    for i in 1..waypoints.len() {
        let prev_wp = waypoints[i - 1];
        let curr_wp = waypoints[i];
        
        let segment_len = ((curr_wp.0 as isize - prev_wp.0 as isize).abs() +
                          (curr_wp.1 as isize - prev_wp.1 as isize).abs()) as f32;
        
        accumulated_distance += segment_len;
        let remaining_to_lookahead = lookahead_distance - accumulated_distance + segment_len;
        
        if remaining_to_lookahead <= 0.5 {
            if accumulated_distance >= lookahead_distance {
                return Some((curr_wp.0 as f32 + 0.5, curr_wp.1 as f32 + 0.5));
            } else {
                let dir_x = if curr_wp.0 > prev_wp.0 { 1.0 } else if curr_wp.0 < prev_wp.0 { -1.0 } else { 0.0 };
                let dir_y = if curr_wp.1 > prev_wp.1 { 1.0 } else if curr_wp.1 < prev_wp.1 { -1.0 } else { 0.0 };

                let target_x = p_x + dir_x * (lookahead_distance);
                let target_y = p_y + dir_y * (lookahead_distance);

                return Some((target_x, target_y));
            }
        } else if accumulated_distance >= lookahead_distance {
            let prev_wp = waypoints[i - 1];
            let dir_x = if curr_wp.0 > prev_wp.0 { 1.0 } else if curr_wp.0 < prev_wp.0 { -1.0 } else { 0.0 };
            let dir_y = if curr_wp.1 > prev_wp.1 { 1.0 } else if curr_wp.1 < prev_wp.1 { -1.0 } else { 0.0 };

            let target_x = p_x + dir_x * (lookahead_distance);
            let target_y = p_y + dir_y * (lookahead_distance);

            return Some((target_x, target_y));
        }
    }

    waypoints.last().map(|&wp| (wp.0 as f32 + 0.5, wp.1 as f32 + 0.5))
}

#[derive(Debug, Clone)]
struct PathProgress {
    last_dropped_waypoint: Option<(usize, usize)>,
    original_target_index: usize,
}

impl Default for PathProgress {
    fn default() -> Self {
        Self {
            last_dropped_waypoint: None,
            original_target_index: 0,
        }
    }
}

fn calculate_path_progress(_p_tile: (usize, usize)) -> PathProgress {
    let progress = PathProgress::default();
    progress
}

fn check_divergence(
    cache: &NavigationCache,
    p_tile: (usize, usize), 
) -> bool {
    const DIVERGENCE_THRESHOLD_TILES: f32 = 1.5; 
    
    if let Some(&current_target) = cache.waypoints.first() {
        let dist_tiles = ((p_tile.0 as isize - current_target.0 as isize).abs() + 
                          (p_tile.1 as isize - current_target.1 as isize).abs()) as f32;

        if dist_tiles > DIVERGENCE_THRESHOLD_TILES {
            return true;
        }

        return false;
    } else {
        return true;
    }
}

/// Update navigation cache with smart node dropping and path progression.
fn update_path_progression(
    p_x: f32,
    p_y: f32,
    task_manager: &mut TaskManager,
) -> Option<(usize, usize)> {
    let p_tile = (p_x as usize, p_y as usize);

    if let Some(cache) = &task_manager.nav_cache {
        if cache.waypoints.is_empty() || cache.active_target_id.is_empty() {
            return None;
        }

        let mut last_dropped = None;
        
        // FIXED: Loop over entire array and safely check bounds for next_wp
        for i in 0..cache.waypoints.len() {
            let wp = cache.waypoints[i];
            
            let dist_to_wp = ((p_tile.0 as isize - wp.0 as isize).abs() + 
                              (p_tile.1 as isize - wp.1 as isize).abs()) as f32;

            if dist_to_wp < 0.5 {
                last_dropped = Some(wp);
                
                if i + 1 < cache.waypoints.len() {
                    let next_wp = cache.waypoints[i + 1];
                    let dist_to_next = ((p_tile.0 as isize - next_wp.0 as isize).abs() + 
                                        (p_tile.1 as isize - next_wp.1 as isize).abs()) as f32;

                    if dist_to_next < 0.5 {
                        continue; 
                    } else {
                        break; 
                    }
                } else {
                    break;
                }
            }
        }

        return last_dropped;
    }
    
    None
}

pub fn update_navigation_cache(
    p_x: f32,
    p_y: f32,
    task_manager: &mut TaskManager,
    interactables: &[Interactable],
    grid: &GameGrid,
) {
    let p_tile = (p_x as usize, p_y as usize);

    match &task_manager.selected_task_id {
        Some(_id) => {},
        None => {
            if task_manager.nav_cache.is_some() {
                task_manager.nav_cache = None;
            }
            return;
        },
    };

    let target_id_to_track = task_manager.selected_task_id.as_ref().unwrap().clone();

    if interactables.iter().find(|i| i.id == target_id_to_track).is_none() {
        return;
    }

    let mut needs_recalc = false;
    let dropped_waypoint = update_path_progression(p_x, p_y, task_manager);

    if let Some(cache) = &mut task_manager.nav_cache {
        if cache.active_target_id != target_id_to_track || cache.waypoints.is_empty() {
            needs_recalc = true;
            cache.active_target_id = target_id_to_track.clone();
        } else if let Some(wp) = dropped_waypoint {
            
            // FIXED: Drain up to and including the passed waypoint to avoid pointing backward
            if let Some(pos) = cache.waypoints.iter().position(|&w| w == wp) {
                cache.waypoints.drain(0..=pos);
                
                if let Some(&first) = cache.waypoints.first() {
                    // FIXED: Mutable borrow conflict removed by directly using `cache`
                    cache.destination_tile = first;
                } else {
                    needs_recalc = true;  
                }
            }

        } else if let Some(&next_wp) = cache.waypoints.first() {
            
            if next_wp == p_tile {
                cache.waypoints.remove(0);
                needs_recalc = true;  
                
                if let Some(&new_first_wp) = cache.waypoints.first() {
                    // FIXED: Mutable borrow conflict removed
                    cache.destination_tile = new_first_wp;
                }
            } else {
                let dist_sq = (p_tile.0 as isize - next_wp.0 as isize).pow(2)
                            + (p_tile.1 as isize - next_wp.1 as isize).pow(2);
                
                if dist_sq > 16 {
                    needs_recalc = true;
                } else if dist_sq == 0 {
                    cache.waypoints.remove(0);
                    needs_recalc = true;
                    
                    if let Some(&new_first_wp) = cache.waypoints.first() {
                        // FIXED: Mutable borrow conflict removed
                        cache.destination_tile = new_first_wp;
                    }
                } else {
                    let diverged = check_divergence(cache, p_tile);
                    
                    if diverged {
                        needs_recalc = true;
                    } else {
                    }
                }
            }
        } else if !cache.waypoints.is_empty() && dropped_waypoint.is_none() {
            needs_recalc = true;
        }
    } else {
        needs_recalc = true;
        
        task_manager.nav_cache = Some(NavigationCache::new(target_id_to_track.clone()));
    }

    if needs_recalc {
        let interactable = match interactables.iter().find(|i| i.id == target_id_to_track) {
            Some(t) => t,
            None => {
                return;  
            }
        };

        let interactable_tile = (interactable.x as usize, interactable.y as usize);
        
        let goal = crate::systems::pathfinding::find_closest_walkable_edge(p_tile, &interactable, grid);
        
        match goal {
            Some(goal_tile) => {
                if let Some(new_path) = crate::systems::pathfinding::a_star_search(p_tile, goal_tile, grid) {
                    
                    // We can safely borrow mutably again here because we are outside the `if let Some(cache)` block
                    let mut_cache = task_manager.nav_cache.as_mut().unwrap();
                    mut_cache.waypoints = new_path;
                    mut_cache.destination_tile = goal_tile;
                } else {
                    if let Some(cache) = &mut task_manager.nav_cache {
                        cache.waypoints.clear();
                    }
                }
            },
            None => {
                if let Some(cache) = &mut task_manager.nav_cache {
                    cache.waypoints.clear();
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct NavigationCache {
    pub active_target_id: String,
    pub destination_tile: (usize, usize),
    pub waypoints: Vec<(usize, usize)>,
}

impl NavigationCache {
    /// Create a new navigation cache for a selected target.
    pub fn new(active_target_id: String) -> Self {
        Self {
            active_target_id,
            destination_tile: (0, 0),
            waypoints: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct NavCacheDebugData {
    pub active_target_id: String,
    pub waypoints: Vec<(usize, usize)>,
    pub destination_tile: (usize, usize),
}

impl From<&NavigationCache> for NavCacheDebugData {
    fn from(cache: &NavigationCache) -> Self {
        Self {
            active_target_id: cache.active_target_id.clone(),
            waypoints: cache.waypoints.clone(),
            destination_tile: cache.destination_tile,
        }
    }
}

// Fade window constants for path-distance-based fading
const FADE_START_DISTANCE: f32 = 12.0; // Full visibility below this distance
const FADE_END_DISTANCE: f32 = 2.0;    // Fully faded at/above this distance

/// Calculate remaining path distance by summing Manhattan distances between consecutive waypoints.
fn calculate_remaining_path_distance(waypoints: &[(usize, usize)]) -> f32 {
    let mut distance = 0.0;

    for i in 1..waypoints.len() {
        let prev = waypoints[i - 1];
        let curr = waypoints[i];

        distance += ((curr.0 as isize - prev.0 as isize).abs() + (curr.1 as isize - prev.1 as isize).abs()) as f32;
    }

    distance
}

/// Calculate total fade distance including player-to-first-waypoint segment for continuous fading without pops.
fn calculate_total_fade_distance(waypoints: &[(usize, usize)], destination_tile: (usize, usize),
                                  player_x: f32, player_y: f32) -> f32 {
    let mut total_distance = 0.0;

    // Add distance from player to first waypoint for continuous fading without pops when nodes are removed
    if !waypoints.is_empty() {
        let first_wp = waypoints[0];
        let dx = first_wp.0 as f32 + 0.5 - player_x;
        let dy = first_wp.1 as f32 + 0.5 - player_y;
        total_distance += (dx * dx + dy * dy).sqrt();
    }

    // Add remaining path segment distances through walls/corners
    for i in 1..waypoints.len() {
        let prev = waypoints[i - 1];
        let curr = waypoints[i];

        total_distance += ((curr.0 as isize - prev.0 as isize).abs() + (curr.1 as isize - prev.1 as isize).abs()) as f32;
    }

    // Add distance from last waypoint to destination tile for complete path coverage
    if let Some(&last_wp) = waypoints.last() {
        let dest_dist = ((destination_tile.0 as isize - last_wp.0 as isize).abs() +
                        (destination_tile.1 as isize - last_wp.1 as isize).abs()) as f32;
        total_distance += dest_dist;
    }

    total_distance
}

/// Calculate fade parameters for arrow rendering based on remaining path distance through walls/corners.
pub fn calculate_arrow_fade_params(cache: &NavigationCache, player_x: f32, player_y: f32) -> Option<(f32, f32)> {
    if cache.waypoints.is_empty() {
        return None; // No path to render
    }

    let remaining_distance = calculate_total_fade_distance(
        &cache.waypoints,
        cache.destination_tile,
        player_x,
        player_y
    );

    // Normalize distance to [0, 1] range for smoothstep interpolation
    let t = ((remaining_distance - FADE_END_DISTANCE) / (FADE_START_DISTANCE - FADE_END_DISTANCE)).clamp(0.0, 1.0);

    // Cubic smoothstep for soft fade transition
    let smooth = t * t * (3.0 - 2.0 * t);

    // Alpha: direct mapping from smooth value
    let alpha = smooth;

    // Scale: never collapses below MIN_SCALE_FACTOR to prevent flickering at tiny sizes
    const MIN_SCALE_FACTOR: f32 = 0.3;
    let scale = MIN_SCALE_FACTOR + smooth * (1.0 - MIN_SCALE_FACTOR);

    // Skip rendering when alpha falls below cutoff threshold
    if alpha < 0.01 {
        return None;
    }

    Some((alpha, scale))
}

fn smooth_angle(
    current: f32,
    target: f32,
    dt: f32,
) -> f32 {
    let mut diff = target - current;

    while diff > std::f32::consts::PI {
        diff -= 2.0 * std::f32::consts::PI;
    }

    while diff < -std::f32::consts::PI {
        diff += 2.0 * std::f32::consts::PI;
    }

    let smoothing_speed = 8.0;

    current + diff * (1.0 - (-smoothing_speed * dt).exp())
}

pub fn draw_task_compass(
    player: &Player,
    task_manager: &TaskManager,
    _interactables: &[Interactable],
    map_data: &MapData,
) {
    let cache = match &task_manager.nav_cache {
        Some(c) => c,
        None => return,
    };

    if cache.waypoints.is_empty() {
        return;
    }

    // Extract player position for fade calculation (bonus: includes player-to-first-waypoint distance)
    let (player_x, player_y) = get_player_center(player);

    // Calculate fade parameters based on remaining path distance through walls/corners - read-only operation
    let (alpha, scale) = match calculate_arrow_fade_params(cache, player_x, player_y) {
        Some(params) => params,
        None => return, // Skip rendering entirely when alpha < 0.01 or no path
    };

    const ORBIT_RADIUS: f32 = 1.5;

    // Calculate arrow center position for orbiting around player
    let (center_x, center_y) = get_player_center(player);

    // Read-only access to compass state - no mutation during rendering
    let current_angle = task_manager.compass_state.current_angle;
    
    let arrow_center_x = center_x + current_angle.cos() * ORBIT_RADIUS;
    let arrow_center_y = center_y + current_angle.sin() * ORBIT_RADIUS;

    let ts = map_data.tile_size;
    const ARROW_SIZE: f32 = 0.4;

    // Apply scale factor to triangle dimensions based on waypoints remaining
    let scaled_arrow_size = ARROW_SIZE * scale;

    let p1 = vec2(
        arrow_center_x + current_angle.cos() * scaled_arrow_size,
        arrow_center_y + current_angle.sin() * scaled_arrow_size,
    );
    let p2 = vec2(
        arrow_center_x + (current_angle + 2.5).cos() * (scaled_arrow_size * 0.8),
        arrow_center_y + (current_angle + 2.5).sin() * (scaled_arrow_size * 0.8),
    );
    let p3 = vec2(
        arrow_center_x + (current_angle - 2.5).cos() * (scaled_arrow_size * 0.8),
        arrow_center_y + (current_angle - 2.5).sin() * (scaled_arrow_size * 0.8),
    );

    // Apply alpha fade to arrow color based on waypoints remaining
    let base_alpha = 0.7;
    let faded_alpha = base_alpha * alpha;
    let arrow_color = Color::new(1.0, 0.8, 0.0, faded_alpha);
    
    draw_triangle(p1 * ts, p2 * ts, p3 * ts, arrow_color);
}

/// Update compass physics using spring-damper system with Hooke's Law.
pub fn update_compass(
    player_x: f32,
    player_y: f32,
    task_manager: &mut TaskManager,
) {
    let target_angle = calculate_target_angle(player_x, player_y, task_manager);

    const SPRING: f32 = 12.0;
    const DAMPING: f32 = 7.0;

    let mut diff = target_angle - task_manager.compass_state.current_angle;

    // Normalize to [-PI, PI] for shortest rotation path
    while diff > std::f32::consts::PI {
        diff -= std::f32::consts::PI * 2.0;
    }
    while diff < -std::f32::consts::PI {
        diff += std::f32::consts::PI * 2.0;
    }

    let accel = diff * SPRING - task_manager.compass_state.angular_velocity * DAMPING;
    task_manager.compass_state.angular_velocity += accel * get_frame_time();
    task_manager.compass_state.current_angle += task_manager.compass_state.angular_velocity * get_frame_time();
}

fn calculate_target_angle(player_x: f32, player_y: f32, task_manager: &TaskManager) -> f32 {
    let cache = match &task_manager.nav_cache {
        Some(c) => c,
        None => return 0.0,
    };

    if cache.waypoints.is_empty() {
        return 0.0;
    }

    // Find the nearest waypoint to use as target direction
    let mut nearest_index = 0;
    let mut nearest_dist = f32::MAX;

    for (i, wp) in cache.waypoints.iter().enumerate() {
        let dx = wp.0 as f32 + 0.5 - player_x;
        let dy = wp.1 as f32 + 0.5 - player_y;
        let dist = dx * dx + dy * dy;

        if dist < nearest_dist {
            nearest_dist = dist;
            nearest_index = i;
        }
    }

    // Get corners and find the next one after our current position
    let corners = CornerWaypoint::detect_corners(&cache.waypoints);

    for corner in &corners {
        if corner.index_in_path > nearest_index {
            return (corner.tile.1 as f32 + 0.5 - player_y).atan2(corner.tile.0 as f32 + 0.5 - player_x);
        }
    }

    // Default to last waypoint direction
    corners.last().map(|c| {
        (c.tile.1 as f32 + 0.5 - player_y).atan2(c.tile.0 as f32 + 0.5 - player_x)
    }).unwrap_or(0.0)
}

fn apply_rotation_smoothing(target_angle: f32, _tile_size: f32) -> f32 {
    return target_angle;
}

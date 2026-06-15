use crate::entities::entity_manager::EntityManager;
use crate::entities::id::EntityId;
use crate::entities::player::Player;
use crate::map::grid::GameGrid;
use crate::rendering::continuous_fov::{
    self,
    VisibilityGeometry,
    DEFAULT_VISION_RADIUS,
};

/// Default interaction radius for player/corpse discovery.
pub const DEFAULT_INTERACTION_RADIUS: f32 = 1.5;

/// Computes distance between two world positions using raw coordinates.
fn compute_distance(x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let dx = x1 - x2;
    let dy = y1 - y2;

    (dx * dx + dy * dy).sqrt()
}

fn player_center(player: &Player) -> macroquad::prelude::Vec2 {
    macroquad::prelude::vec2(
        player.x + player.size * 0.5,
        player.y + player.size * 0.5,
    )
}

/// Finds the nearest visible corpse that can be reported using legacy tile FOV.
///
/// Kept for compatibility/fallback.
pub fn nearest_visible_corpse(
    source_player: &Player,
    entity_manager: &EntityManager,
    grid: &GameGrid,
    radius: f32,
) -> Option<EntityId> {
    let mut closest_id = None;
    let mut min_dist = f32::MAX;
    let observer_center = player_center(source_player);

    for corpse in entity_manager.corpses() {
        if !corpse.can_be_reported() {
            continue;
        }

        let dist = compute_distance(
            source_player.x,
            source_player.y,
            corpse.actor.x,
            corpse.actor.y,
        );

        if dist > radius {
            continue;
        }

        let target_x = (corpse.actor.x + corpse.actor.size * 0.5) as usize;
        let target_y = (corpse.actor.y + corpse.actor.size * 0.5) as usize;

        if !crate::rendering::fov::is_in_fov(
            target_x,
            target_y,
            observer_center.x,
            observer_center.y,
            grid,
        ) {
            continue;
        }

        if dist < min_dist {
            min_dist = dist;
            closest_id = Some(corpse.actor.entity_id);
        }
    }

    closest_id
}

/// Finds the nearest visible living player using legacy tile FOV.
///
/// Kept for compatibility/fallback.
pub fn nearest_visible_player(
    source_player: &Player,
    entity_manager: &EntityManager,
    grid: &GameGrid,
    radius: f32,
) -> Option<EntityId> {
    let mut closest_id = None;
    let mut min_dist = f32::MAX;
    let observer_center = player_center(source_player);

    for player in entity_manager.players() {
        if player.entity_id == source_player.entity_id {
            continue;
        }

        if !player.is_alive() {
            continue;
        }

        let dist = compute_distance(
            source_player.x,
            source_player.y,
            player.x,
            player.y,
        );

        if dist > radius {
            continue;
        }

        let target_x = (player.x + player.size * 0.5) as usize;
        let target_y = (player.y + player.size * 0.5) as usize;

        if !crate::rendering::fov::is_in_fov(
            target_x,
            target_y,
            observer_center.x,
            observer_center.y,
            grid,
        ) {
            continue;
        }

        if dist < min_dist {
            min_dist = dist;
            closest_id = Some(player.entity_id);
        }
    }

    closest_id
}

/// Finds the nearest visible corpse that can be reported using continuous FOV.
///
/// Distance gating remains interaction-radius based. LOS gating uses continuous
/// blocker geometry and multi-sample rectangle visibility.
pub fn nearest_visible_corpse_continuous(
    source_player: &Player,
    entity_manager: &EntityManager,
    visibility_geometry: &VisibilityGeometry,
    radius: f32,
) -> Option<EntityId> {
    let mut closest_id = None;
    let mut min_dist = f32::MAX;
    let observer_center = player_center(source_player);

    for corpse in entity_manager.corpses() {
        if !corpse.can_be_reported() {
            continue;
        }

        let dist = compute_distance(
            source_player.x,
            source_player.y,
            corpse.actor.x,
            corpse.actor.y,
        );

        if dist > radius {
            continue;
        }

        if !continuous_fov::is_rect_partially_visible(
            observer_center,
            corpse.actor.x,
            corpse.actor.y,
            corpse.actor.size,
            DEFAULT_VISION_RADIUS,
            visibility_geometry,
        ) {
            continue;
        }

        if dist < min_dist {
            min_dist = dist;
            closest_id = Some(corpse.actor.entity_id);
        }
    }

    closest_id
}

/// Finds the nearest visible living player using continuous FOV.
///
/// Distance gating remains interaction-radius based. LOS gating uses continuous
/// blocker geometry and multi-sample rectangle visibility.
pub fn nearest_visible_player_continuous(
    source_player: &Player,
    entity_manager: &EntityManager,
    visibility_geometry: &VisibilityGeometry,
    radius: f32,
) -> Option<EntityId> {
    let mut closest_id = None;
    let mut min_dist = f32::MAX;
    let observer_center = player_center(source_player);

    for player in entity_manager.players() {
        if player.entity_id == source_player.entity_id {
            continue;
        }

        if !player.is_alive() {
            continue;
        }

        let dist = compute_distance(
            source_player.x,
            source_player.y,
            player.x,
            player.y,
        );

        if dist > radius {
            continue;
        }

        if !continuous_fov::is_rect_partially_visible(
            observer_center,
            player.x,
            player.y,
            player.size,
            DEFAULT_VISION_RADIUS,
            visibility_geometry,
        ) {
            continue;
        }

        if dist < min_dist {
            min_dist = dist;
            closest_id = Some(player.entity_id);
        }
    }

    closest_id
}
use crate::entities::corpse::Corpse;
use crate::entities::entity_manager::EntityManager;
use crate::entities::life_state::LifeState;
use crate::entities::player::Player;
use crate::map::grid::GameGrid;
use crate::rendering::continuous_fov::{
    self,
    VisibilityGeometry,
    DEFAULT_VISION_RADIUS,
};

/// Represents an entity that is currently visible to the observer.
pub enum VisibleEntity<'a> {
    Player(&'a Player),
    Corpse(&'a Corpse),
    Ghost(&'a Player),
}

fn player_center(player: &Player) -> macroquad::prelude::Vec2 {
    macroquad::prelude::vec2(
        player.x + player.size * 0.5,
        player.y + player.size * 0.5,
    )
}

fn can_see_player_legacy(
    observer: &Player,
    target: &Player,
    grid: &GameGrid,
) -> bool {
    if observer.entity_id == target.entity_id {
        return true;
    }

    let tile_x = (target.x + target.size * 0.5) as usize;
    let tile_y = (target.y + target.size * 0.5) as usize;
    let observer_center = player_center(observer);

    crate::rendering::fov::is_in_fov(
        tile_x,
        tile_y,
        observer_center.x,
        observer_center.y,
        grid,
    )
}

fn can_see_corpse_legacy(
    observer: &Player,
    corpse: &Corpse,
    grid: &GameGrid,
) -> bool {
    let tile_x = (corpse.actor.x + corpse.actor.size * 0.5) as usize;
    let tile_y = (corpse.actor.y + corpse.actor.size * 0.5) as usize;
    let observer_center = player_center(observer);

    crate::rendering::fov::is_in_fov(
        tile_x,
        tile_y,
        observer_center.x,
        observer_center.y,
        grid,
    )
}

fn can_see_player_continuous(
    observer: &Player,
    target: &Player,
    visibility_geometry: &VisibilityGeometry,
) -> bool {
    if observer.entity_id == target.entity_id {
        return true;
    }

    continuous_fov::is_rect_partially_visible(
        player_center(observer),
        target.x,
        target.y,
        target.size,
        DEFAULT_VISION_RADIUS,
        visibility_geometry,
    )
}

fn can_see_corpse_continuous(
    observer: &Player,
    corpse: &Corpse,
    visibility_geometry: &VisibilityGeometry,
) -> bool {
    continuous_fov::is_rect_partially_visible(
        player_center(observer),
        corpse.actor.x,
        corpse.actor.y,
        corpse.actor.size,
        DEFAULT_VISION_RADIUS,
        visibility_geometry,
    )
}

/// Legacy tile-FOV entity collection.
///
/// Kept for compatibility and fallback while continuous FOV is being validated.
pub fn collect_visible_entities<'a>(
    observer: &'a Player,
    entity_manager: &'a EntityManager,
    grid: &'a GameGrid,
    local_player_id: crate::entities::id::EntityId,
) -> Vec<VisibleEntity<'a>> {
    collect_visible_entities_legacy(
        observer,
        entity_manager,
        grid,
        local_player_id,
    )
}

pub fn collect_visible_entities_legacy<'a>(
    observer: &'a Player,
    entity_manager: &'a EntityManager,
    grid: &'a GameGrid,
    local_player_id: crate::entities::id::EntityId,
) -> Vec<VisibleEntity<'a>> {
    let mut visible = Vec::new();
    let mut local_player_entity: Option<VisibleEntity<'a>> = None;

    for player in entity_manager.players() {
        if can_see_player_legacy(observer, player, grid) {
            match player.life_state {
                LifeState::Alive => {
                    if player.entity_id == local_player_id {
                        local_player_entity = Some(VisibleEntity::Player(player));
                    } else {
                        visible.push(VisibleEntity::Player(player));
                    }
                }
                LifeState::Dead => {
                    continue;
                }
                LifeState::Ghost => {
                    visible.push(VisibleEntity::Ghost(player));
                }
            }
        }
    }

    for corpse in entity_manager.corpses() {
        if can_see_corpse_legacy(observer, corpse, grid) {
            visible.push(VisibleEntity::Corpse(corpse));
        }
    }

    if let Some(entity) = local_player_entity {
        visible.push(entity);
    }

    visible
}

/// Continuous-FOV entity collection.
///
/// Uses the CPU-side blocker geometry and rectangle sampling for players/corpses.
/// The local player is still queued last so it renders on top.
pub fn collect_visible_entities_continuous<'a>(
    observer: &'a Player,
    entity_manager: &'a EntityManager,
    visibility_geometry: &'a VisibilityGeometry,
    local_player_id: crate::entities::id::EntityId,
) -> Vec<VisibleEntity<'a>> {
    let mut visible = Vec::new();
    let mut local_player_entity: Option<VisibleEntity<'a>> = None;

    for player in entity_manager.players() {
        if can_see_player_continuous(observer, player, visibility_geometry) {
            match player.life_state {
                LifeState::Alive => {
                    if player.entity_id == local_player_id {
                        local_player_entity = Some(VisibleEntity::Player(player));
                    } else {
                        visible.push(VisibleEntity::Player(player));
                    }
                }
                LifeState::Dead => {
                    continue;
                }
                LifeState::Ghost => {
                    visible.push(VisibleEntity::Ghost(player));
                }
            }
        }
    }

    for corpse in entity_manager.corpses() {
        if can_see_corpse_continuous(observer, corpse, visibility_geometry) {
            visible.push(VisibleEntity::Corpse(corpse));
        }
    }

    if let Some(entity) = local_player_entity {
        visible.push(entity);
    }

    visible
}
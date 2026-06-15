use crate::entities::entity_manager::EntityManager;
use crate::entities::player::Player;
use crate::rendering::continuous_fov::VisibilityGeometry;
use crate::tasks::manager::TaskManager;

use super::interaction_slot::InteractionSlots;
use super::interaction_target::InteractionTarget;

/// Discovers the utility target for a player.
///
/// Utility/task discovery intentionally remains delegated to the existing task
/// interaction system. Continuous FOV only changes report/faction LOS checks.
pub fn discover_utility_target(
    _player_id: u32,
    player_x: f32,
    player_y: f32,
    interactables: &[crate::map::loader::Interactable],
    grid: &crate::map::grid::GameGrid,
    task_manager: &TaskManager,
) -> Option<InteractionTarget> {
    if let Some(interactable) = crate::systems::interactions::get_nearby_interactable(
        player_x,
        player_y,
        interactables,
        grid,
        task_manager,
    ) {
        return Some(InteractionTarget::task_object(interactable.id.clone()));
    }

    None
}

/// Discovers the report target using legacy tile FOV.
///
/// Kept for compatibility/fallback.
pub fn discover_report_target(
    source_player: &Player,
    entity_manager: &EntityManager,
    grid: &crate::map::grid::GameGrid,
) -> Option<InteractionTarget> {
    use super::interaction_queries::{
        nearest_visible_corpse,
        DEFAULT_INTERACTION_RADIUS,
    };

    nearest_visible_corpse(
        source_player,
        entity_manager,
        grid,
        DEFAULT_INTERACTION_RADIUS,
    )
    .map(InteractionTarget::corpse)
}

/// Discovers the report target using continuous FOV.
pub fn discover_report_target_continuous(
    source_player: &Player,
    entity_manager: &EntityManager,
    visibility_geometry: &VisibilityGeometry,
) -> Option<InteractionTarget> {
    use super::interaction_queries::{
        nearest_visible_corpse_continuous,
        DEFAULT_INTERACTION_RADIUS,
    };

    nearest_visible_corpse_continuous(
        source_player,
        entity_manager,
        visibility_geometry,
        DEFAULT_INTERACTION_RADIUS,
    )
    .map(InteractionTarget::corpse)
}

/// Discovers the faction target using legacy tile FOV.
///
/// Kept for compatibility/fallback.
pub fn discover_faction_target(
    source_player: &Player,
    entity_manager: &EntityManager,
    grid: &crate::map::grid::GameGrid,
) -> Option<InteractionTarget> {
    use crate::entities::role::Faction;

    if source_player.role.faction != Faction::Threat {
        return None;
    }

    use super::interaction_queries::{
        nearest_visible_player,
        DEFAULT_INTERACTION_RADIUS,
    };

    nearest_visible_player(
        source_player,
        entity_manager,
        grid,
        DEFAULT_INTERACTION_RADIUS,
    )
    .map(InteractionTarget::player)
}

/// Discovers the faction target using continuous FOV.
pub fn discover_faction_target_continuous(
    source_player: &Player,
    entity_manager: &EntityManager,
    visibility_geometry: &VisibilityGeometry,
) -> Option<InteractionTarget> {
    use crate::entities::role::Faction;

    if source_player.role.faction != Faction::Threat {
        return None;
    }

    use super::interaction_queries::{
        nearest_visible_player_continuous,
        DEFAULT_INTERACTION_RADIUS,
    };

    nearest_visible_player_continuous(
        source_player,
        entity_manager,
        visibility_geometry,
        DEFAULT_INTERACTION_RADIUS,
    )
    .map(InteractionTarget::player)
}

/// Discovers the role target using legacy tile FOV.
///
/// Role-specific discovery is still stubbed.
pub fn discover_role_target(
    _source_player: &Player,
    _entity_manager: &EntityManager,
    _grid: &crate::map::grid::GameGrid,
) -> Option<InteractionTarget> {
    None
}

/// Discovers the role target using continuous FOV.
///
/// Role-specific discovery is still stubbed.
pub fn discover_role_target_continuous(
    _source_player: &Player,
    _entity_manager: &EntityManager,
    _visibility_geometry: &VisibilityGeometry,
) -> Option<InteractionTarget> {
    None
}

/// Populates all interaction slots using the legacy tile-FOV target checks.
///
/// Kept for compatibility/fallback.
pub fn populate_interaction_slots(
    source_player: &Player,
    entity_manager: &EntityManager,
    interactables: &[crate::map::loader::Interactable],
    grid: &crate::map::grid::GameGrid,
    task_manager: &TaskManager,
) -> InteractionSlots {
    let mut slots = InteractionSlots::new();

    slots.utility.target = discover_utility_target(
        source_player.entity_id as u32,
        source_player.x,
        source_player.y,
        interactables,
        grid,
        task_manager,
    );

    slots.report.target = discover_report_target(
        source_player,
        entity_manager,
        grid,
    );

    slots.faction.target = discover_faction_target(
        source_player,
        entity_manager,
        grid,
    );

    slots.role.target = discover_role_target(
        source_player,
        entity_manager,
        grid,
    );

    slots
}

/// Populates all interaction slots using continuous FOV for report/faction LOS.
///
/// Utility/task discovery intentionally remains on the existing interaction
/// system, because it is proximity/task-state driven rather than LOS driven.
pub fn populate_interaction_slots_continuous(
    source_player: &Player,
    entity_manager: &EntityManager,
    interactables: &[crate::map::loader::Interactable],
    grid: &crate::map::grid::GameGrid,
    visibility_geometry: &VisibilityGeometry,
    task_manager: &TaskManager,
) -> InteractionSlots {
    let mut slots = InteractionSlots::new();

    slots.utility.target = discover_utility_target(
        source_player.entity_id as u32,
        source_player.x,
        source_player.y,
        interactables,
        grid,
        task_manager,
    );

    slots.report.target = discover_report_target_continuous(
        source_player,
        entity_manager,
        visibility_geometry,
    );

    slots.faction.target = discover_faction_target_continuous(
        source_player,
        entity_manager,
        visibility_geometry,
    );

    slots.role.target = discover_role_target_continuous(
        source_player,
        entity_manager,
        visibility_geometry,
    );

    slots
}
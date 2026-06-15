use super::actor::Actor;
use super::id::EntityId;
use macroquad::prelude::*;

/// Represents a dead player's body left behind in the world.
///
/// Corpses are static world entities:
/// - Can be reported
/// - Can be consumed by certain roles
/// - Do not move
/// - Do not own gameplay systems
/// - Exist independently from the ghost player
#[derive(Debug)]
pub struct Corpse {
    pub actor: Actor,

    /// The player this corpse belongs to.
    ///
    /// Example:
    /// Player { entity_id: 5 }
    /// dies
    /// Corpse { owner_player_id: 5 }
    pub owner_player_id: EntityId,

    /// Whether this corpse has already been reported.
    ///
    /// Most game flows will remove corpses during meetings,
    /// but keeping this flag gives flexibility later.
    pub reported: bool,
}

impl Corpse {
    /// Creates a corpse at the supplied world position.
    pub fn new(
        entity_id: EntityId,
        owner_player_id: EntityId,
        x: f32,
        y: f32,
    ) -> Self {
        Self {
            actor: Actor::new(
                entity_id,
                x,
                y,
                0.8,            // Same footprint as players for now
                0.0,            // Corpses never move
                Color::new(0.8, 0.4, 0.5, 1.0),  // Muted pink corpse color
            ),
            owner_player_id,
            reported: false,
        }
    }

    /// Render the corpse.
    ///
    /// Currently delegates to Actor rendering.
    /// Can later be replaced with a sprite-based renderer.
    pub fn draw(&self, tile_size: f32) {
        self.actor.draw(tile_size);
    }

    /// Mark the corpse as reported.
    pub fn report(&mut self) {
        self.reported = true;
    }

    /// Returns true if this corpse can still be reported.
    pub fn can_be_reported(&self) -> bool {
        !self.reported
    }
}
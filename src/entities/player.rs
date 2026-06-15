use crate::entities::action::ActionKind;
use macroquad::prelude::*;
use std::ops::{Deref, DerefMut};

pub use super::actor::Actor;

use crate::audio::events::{AudioCue, AudioEvent};
use crate::entities::id::EntityId;
use crate::entities::life_state::LifeState;
use crate::entities::role::Role;
use crate::tasks::manager::TaskManager;

/// Player entity that wraps an Actor and owns gameplay-specific systems.
#[derive(Debug)]
pub struct Player {
    pub actor: Actor,
    pub name: String,
    pub task_manager: TaskManager,
    pub role: Role,
    pub life_state: LifeState,
}

impl Player {
    /// Create a new player at the given grid position with default values.
    pub fn new(entity_id: EntityId, x: f32, y: f32) -> Self {
        Self::with_role(entity_id, x, y, Role::robot())
    }

    /// Create a new player at the given grid position with a specific role.
    pub fn with_role(entity_id: EntityId, x: f32, y: f32, role: Role) -> Self {
        let size = 0.8;
        let speed = 8.0;
        let color = RED;

        Player {
            actor: Actor::new(
                entity_id,
                x,
                y,
                size,
                speed,
                color,
            ),
            name: format!("Player {}", entity_id),
            task_manager: TaskManager::new(),
            role,
            life_state: LifeState::Alive,
        }
    }

    /// Create a new player with a custom name.
    pub fn with_name(
        entity_id: EntityId,
        x: f32,
        y: f32,
        role: Role,
        name: String,
    ) -> Self {
        let size = 0.8;
        let speed = 8.0;
        let color = RED;

        Player {
            actor: Actor::new(
                entity_id,
                x,
                y,
                size,
                speed,
                color,
            ),
            name,
            task_manager: TaskManager::new(),
            role,
            life_state: LifeState::Alive,
        }
    }

    /// Centre position used for audio emission/listening.
    ///
    /// Actor x/y are top-left grid coordinates. Audio should use the centre
    /// point to avoid propagation jitter near walls and tile boundaries.
    pub fn audio_position(&self) -> (f32, f32) {
        (
            self.actor.x + self.actor.size * 0.5,
            self.actor.y + self.actor.size * 0.5,
        )
    }

    /// Update player movement based on WASD input and collision detection.
    pub fn update(&mut self, dt: f32, grid: &crate::map::grid::GameGrid) {
        let mut dx = 0.0;
        let mut dy = 0.0;

        if is_key_down(KeyCode::W) {
            dy += self.speed * dt;
        }

        if is_key_down(KeyCode::S) {
            dy -= self.speed * dt;
        }

        if is_key_down(KeyCode::A) {
            dx -= self.speed * dt;
        }

        if is_key_down(KeyCode::D) {
            dx += self.speed * dt;
        }

        self.actor.apply_movement(dx, dy, grid);

        self.task_manager.update_navigation(self.x, self.y);
    }

    /// Draw the player entity.
    pub fn draw(&self, tile_size: f32) {
        self.actor.draw(tile_size);
    }

    pub fn is_alive(&self) -> bool {
        self.life_state.is_alive()
    }

    pub fn is_dead(&self) -> bool {
        self.life_state.is_dead()
    }

    pub fn is_ghost(&self) -> bool {
        self.life_state.is_ghost()
    }

    /// Set the life state directly.
    pub fn set_life_state(&mut self, state: LifeState) {
        self.life_state = state;
    }

    /// Transition from Dead to Ghost.
    ///
    /// This ensures the Dead-to-Ghost transition is explicit and traceable.
    /// Only transitions if current state is Dead.
    pub fn transition_to_ghost(&mut self) {
        if self.life_state == LifeState::Dead {
            self.life_state = LifeState::Ghost;
        }
    }

    /// Check if this player can perform the given action based on their role.
    pub fn can(&self, action: ActionKind) -> bool {
        self.role.kind.actions().contains(&action)
    }

    /// Emit a spatial audio event at the player's centre position.
    pub fn emit_audio(&self, queue: &mut Vec<AudioEvent>, cue: AudioCue) {
        let (x, y) = self.audio_position();
        crate::audio::emit_spatial(queue, cue, x, y);
    }
}

impl Deref for Player {
    type Target = Actor;

    fn deref(&self) -> &Self::Target {
        &self.actor
    }
}

impl DerefMut for Player {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.actor
    }
}
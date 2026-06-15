use macroquad::prelude::*;

use crate::entities::id::EntityId;

#[derive(Debug)]
pub struct Actor {
    pub entity_id: EntityId,
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub speed: f32,
    pub color: Color,
}

impl Actor {
    pub fn new(entity_id: EntityId, x: f32, y: f32, size: f32, speed: f32, color: Color) -> Self {
        Self { entity_id, x, y, size, speed, color }
    }

    /// Collision-aware movement primitive.
    /// Applies dx/dy to position while checking for collisions with the grid.
    pub fn apply_movement(&mut self, dx: f32, dy: f32, grid: &crate::map::grid::GameGrid) {
        // Move X axis independently with collision check
        if dx != 0.0 {
            use crate::map::collision::is_colliding;
            if !is_colliding(grid, self.x + dx, self.y, self.size) {
                self.x += dx;
            }
        }

        // Move Y axis independently with collision check
        if dy != 0.0 {
            use crate::map::collision::is_colliding;
            if !is_colliding(grid, self.x, self.y + dy, self.size) {
                self.y += dy;
            }
        }
    }

    /// Render the actor as a colored rectangle at grid position.
    pub fn draw(&self, tile_size: f32) {
        use macroquad::prelude::*;
        draw_rectangle(
            self.x * tile_size,
            self.y * tile_size,
            self.size * tile_size,
            self.size * tile_size,
            self.color,
        );
    }
}

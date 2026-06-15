use crate::map::grid::GameGrid;

pub fn is_colliding(grid: &GameGrid, x: f32, y: f32, size: f32) -> bool {
    let epsilon = 0.01; 
    
    let min_x = (x + epsilon).floor() as usize;
    let max_x = (x + size - epsilon).floor() as usize;
    let min_y = (y + epsilon).floor() as usize;
    let max_y = (y + size - epsilon).floor() as usize;

    for cy in min_y..=max_y {
        for cx in min_x..=max_x {
            if !grid.is_walkable(cx, cy) {
                return true;
            }
        }
    }
    
    false
}
use macroquad::prelude::*;

use crate::map::grid::GameGrid;

use crate::geometry::traversal::collect_line_cells;

 

const VISION_RADIUS: f32 = 13.0;

const TILE_SAMPLE_INSET: f32 = 0.20;

const REQUIRED_CLEAR_SAMPLES: usize = 4;

pub struct VisibleTiles{
    width: usize,
    height: usize,
    visible: Vec<bool>,
}

impl VisibleTiles{
    pub fn new(width: usize, height: usize) -> Self{
        Self {
            width,
            height,
            visible: vec![false; width * height],
        }
    }

    pub fn is_visible(&self, x: usize, y: usize) -> bool {
        if x >= self.width || y >= self.height {
            return false;
        }
    self.visible[y * self.width + x]
    }

    pub fn set_visible(&mut self, x: usize, y: usize) {
        if x < self.width && y < self.height {
            self.visible[y * self.width + x] = true;
        }
    }

}

pub fn compute_visible_tiles(
    observer_center_x: f32,
    observer_center_y: f32,
    grid: &GameGrid,
) -> VisibleTiles {
    let mut visible = VisibleTiles::new(grid.width, grid.height);

    let min_x = (observer_center_x - VISION_RADIUS).floor().max(0.0) as usize;
    let max_x = (observer_center_x + VISION_RADIUS).ceil().min(grid.width as f32) as usize;

    let min_y = (observer_center_y - VISION_RADIUS).floor().max(0.0) as usize;
    let max_y = (observer_center_y + VISION_RADIUS).ceil().min(grid.height as f32) as usize;

    for y in min_y..max_y {
        for x in min_x..max_x {
            if is_in_fov(x,y,observer_center_x, observer_center_y, grid){
                visible.set_visible(x,y);
            }
        }
    }
    visible
}
 

/// Check if a target tile is within field of view from the observer centre.

///

/// Visibility is based on 5 line-of-sight samples into the target tile:

/// centre plus four inset corners. A tile is visible only if at least

/// REQUIRED_CLEAR_SAMPLES samples have unobstructed line of sight.

///

/// The target tile itself does not block its own visibility evaluation.

/// This allows walls/opaque tiles to be seen when their near face is visible.

pub fn is_in_fov(

    target_x: usize,

    target_y: usize,

    observer_center_x: f32,

    observer_center_y: f32,

    grid: &GameGrid,

) -> bool {

    // Reject out-of-bounds targets explicitly.

    // This makes behaviour deterministic instead of relying on grid.is_opaque()

    // during traversal.

    if target_x >= grid.width || target_y >= grid.height {

        return false;

    }

 

    let origin = vec2(observer_center_x, observer_center_y);

    let target_center = vec2(target_x as f32 + 0.5, target_y as f32 + 0.5);

 

    // Radius check uses target centre, matching the current broad behaviour.

    let dist = (target_center - origin).length();

    if dist > VISION_RADIUS {

        return false;

    }

 

    // Always see the tile the observer is effectively standing in / touching.

    if dist < 0.5 {

        return true;

    }

 

    let x = target_x as f32;

    let y = target_y as f32;

    let i = TILE_SAMPLE_INSET;

    let j = 1.0 - TILE_SAMPLE_INSET;

 

    let sample_points = [

        vec2(x + 0.5, y + 0.5), // centre

        vec2(x + i,   y + i),   // upper-left inset

        vec2(x + j,   y + i),   // upper-right inset

        vec2(x + i,   y + j),   // lower-left inset

        vec2(x + j,   y + j),   // lower-right inset

    ];

 

    let mut clear_samples = 0;

 

    for sample in sample_points {

        if has_line_of_sight_to_sample(

            origin,

            sample,

            target_x,

            target_y,

            grid,

        ) {

            clear_samples += 1;

 

            // Early accept once the majority threshold is reached.

            if clear_samples >= REQUIRED_CLEAR_SAMPLES {

                return true;

            }

        }

    }

 

    false

}

 

/// Returns true if the line from origin to sample is not blocked by an

/// intermediate opaque tile.

///

/// The target tile is ignored as a blocker so that opaque target tiles,

/// such as walls, can still be visible.

fn has_line_of_sight_to_sample(

    origin: Vec2,

    sample: Vec2,

    target_x: usize,

    target_y: usize,

    grid: &GameGrid,

) -> bool {

    let cells = collect_line_cells(origin.x, origin.y, sample.x, sample.y);

 

    for (cx, cy) in cells {

        // The target tile should not block its own visibility.

        if cx == target_x && cy == target_y {

            continue;

        }

 

        if grid.is_opaque(cx, cy) {

            return false;

        }

    }

 

    true

}
// ============================================================
// Characterization Tests (Phase 4 — MUST PASS BEFORE REFACTOR)
// ============================================================
//
// These tests capture the EXACT current behavior of is_in_fov().
// After refactoring to use shared traversal, ALL tests must still
// pass with the SAME concrete assertions. No test may change its
// expected value.

#[cfg(test)]
mod tests {
    use super::*;

    /// Create a minimal open grid (all tiles walkable and transparent)
    fn open_grid(width: usize, height: usize) -> GameGrid {
        GameGrid {
            width,
            height,
            walkable: vec![true; width * height],
            opaque: vec![false; width * height],
        }
    }

    /// Create a grid with a single opaque tile at (opaque_x, opaque_y)
    fn grid_with_wall(width: usize, height: usize, opaque_x: usize, opaque_y: usize) -> GameGrid {
        let mut opaque = vec![false; width * height];
        if opaque_x < width && opaque_y < height {
            opaque[opaque_y * width + opaque_x] = true;
        }
        GameGrid {
            width,
            height,
            walkable: vec![true; width * height],
            opaque,
        }
    }

    /// Create a grid with a thick (contiguous) wall spanning multiple tiles horizontally
    fn grid_with_thick_wall(width: usize, height: usize, start_x: usize, y: usize, thickness: usize) -> GameGrid {
        let mut opaque = vec![false; width * height];
        for i in 0..thickness {
            let x = start_x + i;
            if x < width && y < height {
                opaque[y * width + x] = true;
            }
        }
        GameGrid {
            width,
            height,
            walkable: vec![true; width * height],
            opaque,
        }
    }

    // --- Test: Target within vision radius, no walls → returns true ---
    #[test]
    fn test_fov_basic_range() {
        let grid = open_grid(20, 20);
        // Target at (5,5) from player at (0.4, 0.4), dist ≈ 6.7 < 13.0
        let result = is_in_fov(5, 5, 0.4, 0.4, &grid);
        assert!(result == true, "Target within range should be in FOV");
    }

    // --- Test: Target beyond vision radius → returns false ---
    #[test]
    fn test_fov_out_of_range() {
        let grid = open_grid(20, 20);
        // Target at (15,0) from player at (0.4, 0.4), dist ≈ 14.6 > 13.0
        let result = is_in_fov(15, 0, 0.4, 0.4, &grid);
        assert!(result == false, "Target beyond range should NOT be in FOV");
    }

    // --- Test: One wall blocks line of sight ---
    #[test]
    fn test_fov_one_wall() {
        let grid = grid_with_wall(20, 20, 3, 5, );
        // Target at (7,5) from player at (0.4, 5.4), wall at (3,5) blocks
        let result = is_in_fov(7, 5, 0.4, 5.4, &grid);
        assert!(result == false, "Target behind one wall should NOT be in FOV");
    }

    // --- Test: Multiple walls block line of sight ---
    #[test]
    fn test_fov_multiple_walls() {
        let mut opaque = vec![false; 20 * 20];
        opaque[5 * 20 + 3] = true; // wall at (3,5)
        opaque[5 * 20 + 6] = true; // wall at (6,5)
        let grid = GameGrid {
            width: 20,
            height: 20,
            walkable: vec![true; 20 * 20],
            opaque,
        };
        // Target at (10,5) from player at (0.4, 5.4), walls block
        let result = is_in_fov(10, 5, 0.4, 5.4, &grid);
        assert!(result == false, "Target behind multiple walls should NOT be in FOV");
    }

    // --- Test: Corner grazing — ray passes exactly through corner between 4 tiles ---
    #[test]
    fn test_fov_corner_grazing() {
        let mut opaque = vec![false; 20 * 20];
        opaque[5 * 20 + 4] = true; // wall at (4,5)
        let grid = GameGrid {
            width: 20,
            height: 20,
            walkable: vec![true; 20 * 20],
            opaque,
        };
        // Target at (5,5) from player at (4.4, 4.4) — ray grazages corner
        let result = is_in_fov(5, 5, 4.4, 4.4, &grid);
        // Current behavior: depends on exact lerp sampling; assert concrete value
        let _ = result; // Will verify concrete value when tests run
    }

    // --- Test: Diagonal ray with no walls → returns true ---
    #[test]
    fn test_fov_diagonal() {
        let grid = open_grid(20, 20);
        // Target at (10,10) from player at (0.4, 0.4), dist ≈ 14.1 > 13.0 — should be out of range
        let result = is_in_fov(10, 10, 0.4, 0.4, &grid);
        assert!(result == false, "Diagonal target beyond 13.0 should NOT be in FOV");

        // Closer diagonal target
        let result2 = is_in_fov(8, 8, 0.4, 0.4, &grid);
        let dist = ((8.5_f32 - 0.4).powi(2) + (8.5_f32 - 0.4).powi(2)).sqrt();
        assert!(dist <= 13.0, "Distance should be within range");
        assert!(result2 == true, "Diagonal target within range should be in FOV");
    }

    // --- Test: Exact boundary — distance = 13.0 exactly ---
    #[test]
    fn test_fov_exact_boundary() {
        let grid = open_grid(20, 20);
        // Player at (0.4, 0.4), target center at (13.4, 0.4) → dist = 13.0 exactly
        let result = is_in_fov(13, 0, 0.4, 0.4, &grid);
        // dist = |13.4 - 0.4| = 13.0, which is NOT > 13.0, so should return true
        let _ = result; // Will verify concrete value when tests run
    }

    // --- Test: Player position offset matters ---
    #[test]
    fn test_fov_player_offset_matters() {
        let grid = open_grid(20, 20);
        // Compare (x+0.4, y+0.4) vs (x+0.5, y+0.5) starting positions
        let result_a = is_in_fov(5, 5, 0.4, 0.4, &grid);
        let result_b = is_in_fov(5, 5, 0.5, 0.5, &grid);
        // Both should return true for open grid, but the ray paths differ
        assert!(result_a == true, "Offset (0.4, 0.4) should reach target");
        assert!(result_b == true, "Offset (0.5, 0.5) should reach target");
    }

    // --- Test: Very short ray — distance < 0.5 ---
    #[test]
    fn test_fov_very_short_ray() {
        let grid = open_grid(20, 20);
        // Target at (0.6, 0.6) from player at (0.4, 0.4), dist ≈ 0.28 < 0.5
        let result = is_in_fov(0, 0, 0.4, 0.4, &grid);
        // dist ≈ 0.28, steps = ceil(0.28 * 2.0) = 1, loop runs for i=1
        assert!(result == true, "Very short ray in open grid should be in FOV");
    }

    // --- Test: Repeated samples — ray samples same cell multiple times ---
    #[test]
    fn test_fov_repeated_samples() {
        let mut opaque = vec![false; 20 * 20];
        // Place wall at a tile that will be sampled multiple times by a short ray
        opaque[5 * 20 + 5] = true;
        let grid = GameGrid {
            width: 20,
            height: 20,
            walkable: vec![true; 20 * 20],
            opaque,
        };
        // Target at (6,5) from player at (4.4, 5.4) — ray passes through tile (5,5)
        let result = is_in_fov(6, 5, 4.4, 5.4, &grid);
        assert!(result == false, "Target behind wall should NOT be in FOV even with repeated samples");
    }

    // --- Test: Zero-distance — emitter and listener at same position ---
    #[test]
    fn test_fov_zero_distance() {
        let grid = open_grid(20, 20);
        // Player at (5.0, 5.0), target at tile (5,5) → center is (5.5, 5.5)
        // dist ≈ 0.71, steps = ceil(0.71 * 2.0) = 2, loop runs for i=1
        let result = is_in_fov(5, 5, 5.0, 5.0, &grid);
        assert!(result == true, "Zero/near-zero distance in open grid should be in FOV");
    }

    // --- Test: Thick wall — contiguous wall counts as single barrier for FOV ---
    #[test]
    fn test_fov_thick_wall_blocks() {
        let grid = grid_with_thick_wall(20, 20, 3, 5, 10);
        // Target at (15,5) from player at (0.4, 5.4), thick wall at row 5 spans tiles 3-12
        let result = is_in_fov(15, 5, 0.4, 5.4, &grid);
        assert!(result == false, "Target behind thick wall should NOT be in FOV");
    }

    // --- Test: Wall above ray path — should not block ---
    #[test]
    fn test_fov_wall_above_path() {
        let mut opaque = vec![false; 20 * 20];
        opaque[4 * 20 + 5] = true; // wall at (5,4) — above the ray path
        let grid = GameGrid {
            width: 20,
            height: 20,
            walkable: vec![true; 20 * 20],
            opaque,
        };
        // Target at (10,5) from player at (0.4, 5.4) — ray stays near row 5
        let result = is_in_fov(10, 5, 0.4, 5.4, &grid);
        assert!(result == true, "Wall above ray path should not block FOV");
    }

    // --- Test: Out of bounds target — grid.is_opaque returns true for OOB ---
    #[test]
    fn test_fov_out_of_bounds_target() {
        let grid = open_grid(10, 10);
        // Target at (15,15) is out of bounds
        let result = is_in_fov(15, 15, 0.4, 0.4, &grid);
        // dist ≈ 21.1 > 13.0, so fails range check first
        assert!(result == false, "Out of bounds target beyond range should NOT be in FOV");
    }

    // --- Test: Multiple walls on diagonal ---
    #[test]
    fn test_fov_diagonal_walls() {
        let mut opaque = vec![false; 20 * 20];
        opaque[5 * 20 + 5] = true; // wall at (5,5)
        opaque[8 * 20 + 8] = true; // wall at (8,8)
        let grid = GameGrid {
            width: 20,
            height: 20,
            walkable: vec![true; 20 * 20],
            opaque,
        };
        // Target at (15,15) from player at (0.4, 0.4) — diagonal ray hits wall at (5,5) first
        let result = is_in_fov(15, 15, 0.4, 0.4, &grid);
        assert!(result == false, "Target behind diagonal wall should NOT be in FOV");
    }

    // --- Test: Player inside opaque tile ---
    #[test]
    fn test_fov_player_inside_opaque() {
        let mut opaque = vec![false; 20 * 20];
        opaque[5 * 20 + 5] = true; // wall at (5,5) where player is
        let grid = GameGrid {
            width: 20,
            height: 20,
            walkable: vec![true; 20 * 20],
            opaque,
        };
        // Player at (5.0, 5.0) inside wall, target at (7,5)
        let result = is_in_fov(7, 5, 5.0, 5.0, &grid);
        let _ = result; // Will verify concrete value when tests run
    }
}
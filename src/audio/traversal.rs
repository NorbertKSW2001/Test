use crate::map::grid::GameGrid;

const EPSILON: f32 = 0.000_001;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AudioRayStep {
    pub cell_x: isize,
    pub cell_y: isize,
    pub distance_delta: f32,
    pub distance_from_start: f32,
    pub blocking: bool,
}

pub fn is_audio_blocking(grid: &GameGrid, x: isize, y: isize) -> bool {
    if x < 0 || y < 0 {
        return true;
    }

    grid.is_opaque(x as usize, y as usize)
}

fn cell_coord(value: f32) -> isize {
    value.floor() as isize
}

fn sign_step(value: f32) -> isize {
    if value > 0.0 {
        1
    } else if value < 0.0 {
        -1
    } else {
        0
    }
}

fn first_boundary_distance(pos: f32, cell: isize, dir: f32, step: isize) -> f32 {
    if step > 0 {
        (((cell + 1) as f32) - pos) / dir
    } else if step < 0 {
        (pos - cell as f32) / -dir
    } else {
        f32::INFINITY
    }
}

fn delta_distance_per_cell(dir: f32, step: isize) -> f32 {
    if step == 0 {
        f32::INFINITY
    } else {
        1.0 / dir.abs()
    }
}

/// Trace the grid cells crossed by a line segment from start to end.
///
/// Distances are expressed in the same world/grid units as actor positions.
/// The returned steps are ordered from emitter to listener.
///
/// This is deliberately separate from geometry::traversal::collect_line_cells().
/// Audio needs true path-order traversal, signed cells, and distance deltas.
pub fn trace_audio_ray(
    start_x: f32,
    start_y: f32,
    end_x: f32,
    end_y: f32,
    grid: &GameGrid,
) -> Vec<AudioRayStep> {
    let dx = end_x - start_x;
    let dy = end_y - start_y;
    let total_distance = (dx * dx + dy * dy).sqrt();

    if total_distance <= EPSILON {
        return Vec::new();
    }

    let dir_x = dx / total_distance;
    let dir_y = dy / total_distance;

    let step_x = sign_step(dir_x);
    let step_y = sign_step(dir_y);

    let mut cell_x = cell_coord(start_x);
    let mut cell_y = cell_coord(start_y);

    let mut next_x_distance = first_boundary_distance(start_x, cell_x, dir_x, step_x);
    let mut next_y_distance = first_boundary_distance(start_y, cell_y, dir_y, step_y);

    if next_x_distance < 0.0 && next_x_distance.abs() <= EPSILON {
        next_x_distance = 0.0;
    }

    if next_y_distance < 0.0 && next_y_distance.abs() <= EPSILON {
        next_y_distance = 0.0;
    }

    let delta_x_distance = delta_distance_per_cell(dir_x, step_x);
    let delta_y_distance = delta_distance_per_cell(dir_y, step_y);

    let mut travelled = 0.0;
    let mut steps = Vec::new();

    // Conservative safety cap. The ray should always terminate by total_distance,
    // but this avoids accidental infinite loops if an edge case is introduced later.
    let max_steps = ((grid.width + grid.height) * 4)
        .max(total_distance.ceil() as usize * 8)
        .max(64);

    while travelled < total_distance - EPSILON && steps.len() < max_steps {
        let next_distance = next_x_distance
            .min(next_y_distance)
            .min(total_distance);

        let distance_delta = (next_distance - travelled).max(0.0);

        steps.push(AudioRayStep {
            cell_x,
            cell_y,
            distance_delta,
            distance_from_start: next_distance,
            blocking: is_audio_blocking(grid, cell_x, cell_y),
        });

        travelled = next_distance;

        if travelled >= total_distance - EPSILON {
            break;
        }

        let hit_x = (next_x_distance - next_distance).abs() <= EPSILON;
        let hit_y = (next_y_distance - next_distance).abs() <= EPSILON;

        if hit_x {
            cell_x += step_x;
            next_x_distance += delta_x_distance;
        }

        if hit_y {
            cell_y += step_y;
            next_y_distance += delta_y_distance;
        }

        if !hit_x && !hit_y {
            break;
        }
    }

    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open_grid(width: usize, height: usize) -> GameGrid {
        GameGrid {
            width,
            height,
            walkable: vec![true; width * height],
            opaque: vec![false; width * height],
        }
    }

    fn grid_with_opaque_cells(width: usize, height: usize, cells: &[(usize, usize)]) -> GameGrid {
        let mut grid = open_grid(width, height);

        for &(x, y) in cells {
            grid.opaque[y * width + x] = true;
        }

        grid
    }

    #[test]
    fn zero_length_ray_returns_no_steps() {
        let grid = open_grid(10, 10);
        let steps = trace_audio_ray(5.0, 5.0, 5.0, 5.0, &grid);

        assert!(steps.is_empty());
    }

    #[test]
    fn horizontal_ray_progresses_in_order() {
        let grid = open_grid(20, 20);
        let steps = trace_audio_ray(0.5, 5.5, 10.5, 5.5, &grid);

        assert!(!steps.is_empty());

        for step in &steps {
            assert_eq!(step.cell_y, 5);
        }

        assert!(steps.first().unwrap().cell_x <= steps.last().unwrap().cell_x);
    }

    #[test]
    fn vertical_ray_progresses_in_order() {
        let grid = open_grid(20, 20);
        let steps = trace_audio_ray(5.5, 0.5, 5.5, 10.5, &grid);

        assert!(!steps.is_empty());

        for step in &steps {
            assert_eq!(step.cell_x, 5);
        }

        assert!(steps.first().unwrap().cell_y <= steps.last().unwrap().cell_y);
    }

    #[test]
    fn diagonal_ray_returns_ordered_steps() {
        let grid = open_grid(20, 20);
        let steps = trace_audio_ray(0.5, 0.5, 10.5, 10.5, &grid);

        assert!(!steps.is_empty());

        for pair in steps.windows(2) {
            assert!(pair[1].distance_from_start >= pair[0].distance_from_start);
        }
    }

    #[test]
    fn out_of_bounds_negative_cells_are_blocking() {
        let grid = open_grid(10, 10);
        let steps = trace_audio_ray(-2.5, 5.5, 2.5, 5.5, &grid);

        assert!(!steps.is_empty());
        assert!(steps.iter().any(|s| s.cell_x < 0));
        assert!(steps.iter().filter(|s| s.cell_x < 0).all(|s| s.blocking));
    }

    #[test]
    fn opaque_cells_are_marked_blocking() {
        let grid = grid_with_opaque_cells(20, 20, &[(5, 5)]);
        let steps = trace_audio_ray(0.5, 5.5, 10.5, 5.5, &grid);

        assert!(steps.iter().any(|s| {
            s.cell_x == 5 && s.cell_y == 5 && s.blocking
        }));
    }

    #[test]
    fn reverse_direction_has_valid_steps() {
        let grid = open_grid(20, 20);

        let forward = trace_audio_ray(0.5, 0.5, 10.5, 10.5, &grid);
        let reverse = trace_audio_ray(10.5, 10.5, 0.5, 0.5, &grid);

        assert!(!forward.is_empty());
        assert!(!reverse.is_empty());
    }
}
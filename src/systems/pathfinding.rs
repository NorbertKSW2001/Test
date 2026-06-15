use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};
use crate::map::loader::Interactable;
// Replace this with the actual path to your GameGrid struct
use crate::map::grid::GameGrid; 

// --- 1. A* State & Heuristic Structures ---

#[derive(Copy, Clone, Eq, PartialEq)]
struct State {
    cost: u32,
    position: (usize, usize),
}

// We must implement Ord so the BinaryHeap acts as a Min-Heap (pops lowest cost first)
impl Ord for State {
    fn cmp(&self, other: &Self) -> Ordering {
        // Notice the reversed order here to make it a min-heap
        other.cost.cmp(&self.cost)
            .then_with(|| self.position.cmp(&other.position))
    }
}

impl PartialOrd for State {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

// Diagonal heuristic matching our 10/14 movement costs
fn heuristic(a: (usize, usize), b: (usize, usize)) -> u32 {
    let dx = (a.0 as isize - b.0 as isize).abs() as u32;
    let dy = (a.1 as isize - b.1 as isize).abs() as u32;
    
    if dx > dy {
        14 * dy + 10 * (dx - dy)
    } else {
        14 * dx + 10 * (dy - dx)
    }
}

// --- 2. The Core Algorithms ---

/// Finds the closest walkable tile adjacent to an interactable object
pub fn find_closest_walkable_edge(
    player_tile: (usize, usize),
    target: &Interactable,
    grid: &GameGrid,
) -> Option<(usize, usize)> {
    // Cast the interactable's f32 world coordinates to grid coordinates
    let tx = target.x as usize;
    let ty = target.y as usize;

    // Define the 4 adjacent orthogonal tiles (North, South, East, West)
    // We use isize temporarily to prevent underflow panics at map edges (e.g., x = 0 - 1)
    let potential_tiles: [(isize, isize); 4] = [
        (tx as isize, ty as isize - 1), // Up
        (tx as isize, ty as isize + 1), // Down
        (tx as isize - 1, ty as isize), // Left
        (tx as isize + 1, ty as isize), // Right
    ];

    let mut best_tile = None;
    let mut lowest_distance = u32::MAX;

    for (nx, ny) in potential_tiles.iter() {
        // Skip if coordinates are off the grid
        if *nx < 0 || *ny < 0 {
            continue;
        }
        
        let ux = *nx as usize;
        let uy = *ny as usize;

        // Check if this adjacent tile is actually walkable floor
        // (Assumes your GameGrid has an `is_walkable` method)
        if grid.is_walkable(ux, uy) {
            // Calculate distance to player to find the *closest* edge
            let dist = heuristic(player_tile, (ux, uy));
            if dist < lowest_distance {
                lowest_distance = dist;
                best_tile = Some((ux, uy));
            }
        }
    }

    best_tile
}

/// Executes the A* Pathfinding algorithm to generate a list of waypoints
pub fn a_star_search(
    start: (usize, usize),
    goal: (usize, usize),
    grid: &GameGrid,
) -> Option<Vec<(usize, usize)>> {
    // If the player is already standing on the goal, return an empty path
    if start == goal {
        return Some(vec![]);
    }

    let mut open_set = BinaryHeap::new();
    let mut came_from: HashMap<(usize, usize), (usize, usize)> = HashMap::new();
    let mut g_score: HashMap<(usize, usize), u32> = HashMap::new();

    // Initialize the start node
    g_score.insert(start, 0);
    open_set.push(State {
        cost: heuristic(start, goal),
        position: start,
    });

    // 8-directional movement offsets (x, y, movement_cost)
    let directions: [(isize, isize, u32); 8] = [
        (0, -1, 10),  // Up
        (0, 1, 10),   // Down
        (-1, 0, 10),  // Left
        (1, 0, 10),   // Right
        (-1, -1, 14), // Top-Left
        (1, -1, 14),  // Top-Right
        (-1, 1, 14),  // Bottom-Left
        (1, 1, 14),   // Bottom-Right
    ];

    while let Some(State { cost: _, position: current }) = open_set.pop() {
        if current == goal {
            // We reached the destination! Reconstruct the path backwards
            let mut path = vec![current];
            let mut curr = current;
            while let Some(&prev) = came_from.get(&curr) {
                path.push(prev);
                curr = prev;
            }
            path.reverse();
            // Remove the start tile from the path, since we are already standing on it
            if !path.is_empty() {
                path.remove(0); 
            }
            return Some(path);
        }

        let current_g = *g_score.get(&current).unwrap_or(&u32::MAX);

        for (dx, dy, move_cost) in directions.iter() {
            let nx = current.0 as isize + dx;
            let ny = current.1 as isize + dy;

            // Bounds check
            if nx < 0 || ny < 0 {
                continue;
            }

            let neighbor = (nx as usize, ny as usize);

            // Wall/Obstacle check
            if !grid.is_walkable(neighbor.0, neighbor.1) {
                continue;
            }

            // Optional: Corner-cutting prevention
            // If moving diagonally, check if the two orthogonal tiles sharing that corner are walkable.
            // If they are walls, skip this neighbor so the player doesn't clip through corners.
            if *move_cost == 14 {
                if !grid.is_walkable(current.0, neighbor.1) || !grid.is_walkable(neighbor.0, current.1) {
                    continue; 
                }
            }

            let tentative_g = current_g + move_cost;

            // If we found a faster route to this neighbor, record it
            if tentative_g < *g_score.get(&neighbor).unwrap_or(&u32::MAX) {
                came_from.insert(neighbor, current);
                g_score.insert(neighbor, tentative_g);
                let f_score = tentative_g + heuristic(neighbor, goal);
                
                open_set.push(State {
                    cost: f_score,
                    position: neighbor,
                });
            }
        }
    }

    // Open set is empty and goal was never reached (Path is completely blocked)
    None
}
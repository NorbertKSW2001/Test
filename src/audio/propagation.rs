use crate::audio::events::AudioCue;
use crate::audio::traversal::{trace_audio_ray, AudioRayStep};
use crate::map::grid::GameGrid;

/// Base strength for the debug beep cue.
///
/// This is intentionally still just Beep for now. Future cues can be added by
/// extending base_strength(), without changing the propagation model.
pub const BASE_STRENGTH_BEEP: f32 = 1.0;

/// Energy retained per tile of geometric travel.
///
/// Example: 0.90 means every tile travelled keeps 90% of remaining sound energy.
pub const OPEN_KEEP_RATE: f32 = 0.90;

/// Fixed energy removed when sound enters an opaque/blocking region.
pub const BLOCKER_FIXED_PENALTY: f32 = 0.30;

/// Percentage of post-penalty energy retained after entering a blocker.
pub const BLOCKER_KEEP_PERCENT: f32 = 0.75;

/// Energy below this value is treated as inaudible and will not be played.
pub const HEARING_THRESHOLD: f32 = 0.03;

/// Tiny distance threshold for same-point emitter/listener cases.
const POSITION_EPSILON: f32 = 0.000_001;

/// Get the source strength for an audio cue.
///
/// Important design principle:
/// cue profiles define source strength only. Wall penetration, audible distance,
/// and clipping are derived from the shared propagation constants.
pub fn base_strength(cue: &AudioCue) -> f32 {
    match cue {
        AudioCue::Beep => BASE_STRENGTH_BEEP,
    }
}

/// Compute the theoretical maximum open-space distance for a source strength.
///
/// This assumes no blockers. It is used as a cheap broad-phase rejection test.
/// Actual audibility is still decided by path-ordered grid propagation.
pub fn theoretical_open_distance_for_strength(base_strength: f32) -> f32 {
    if base_strength <= HEARING_THRESHOLD {
        return 0.0;
    }

    if OPEN_KEEP_RATE <= 0.0 {
        return 0.0;
    }

    if OPEN_KEEP_RATE >= 1.0 {
        return f32::INFINITY;
    }

    (HEARING_THRESHOLD / base_strength).ln() / OPEN_KEEP_RATE.ln()
}

fn apply_distance_attenuation(energy: f32, distance: f32) -> f32 {
    if energy <= 0.0 {
        return 0.0;
    }

    if distance <= 0.0 {
        return energy;
    }

    energy * OPEN_KEEP_RATE.powf(distance)
}

fn apply_blocker_entry_penalty(energy: f32) -> f32 {
    let post_fixed = (energy - BLOCKER_FIXED_PENALTY).max(0.0);
    post_fixed * BLOCKER_KEEP_PERCENT
}

fn energy_to_volume(energy: f32) -> f32 {
    if energy < HEARING_THRESHOLD {
        0.0
    } else {
        energy.clamp(0.0, 1.0)
    }
}

fn count_blocker_entries(steps: &[AudioRayStep]) -> usize {
    if steps.is_empty() {
        return 0;
    }

    let mut previous_blocking = steps[0].blocking;
    let mut entries = 0;

    for step in steps.iter().skip(1) {
        if !previous_blocking && step.blocking {
            entries += 1;
        }

        previous_blocking = step.blocking;
    }

    entries
}

/// Compute mono playback volume for a spatial sound.
///
/// Propagation model:
/// 1. Start with cue base strength.
/// 2. Reject if listener is farther than the derived open-space maximum.
/// 3. Traverse the grid from emitter to listener in path order.
/// 4. Apply blocker penalty when entering an opaque region.
/// 5. Apply distance attenuation over travelled distance.
/// 6. Clip below the hearing threshold.
/// 7. Convert final energy to playback volume.
pub fn compute_volume(
    cue: &AudioCue,
    listener_x: f32,
    listener_y: f32,
    emitter_x: f32,
    emitter_y: f32,
    grid: &GameGrid,
) -> f32 {
    let mut energy = base_strength(cue);

    if energy < HEARING_THRESHOLD {
        return 0.0;
    }

    let dx = listener_x - emitter_x;
    let dy = listener_y - emitter_y;
    let distance = (dx * dx + dy * dy).sqrt();

    if distance <= POSITION_EPSILON {
        return energy_to_volume(energy);
    }

    let max_open_distance = theoretical_open_distance_for_strength(energy);

    if distance > max_open_distance {
        return 0.0;
    }

    let steps = trace_audio_ray(
        emitter_x,
        emitter_y,
        listener_x,
        listener_y,
        grid,
    );

    if steps.is_empty() {
        return energy_to_volume(energy);
    }

    let mut previous_blocking = steps[0].blocking;

    for (index, step) in steps.iter().enumerate() {
        if index > 0 && !previous_blocking && step.blocking {
            energy = apply_blocker_entry_penalty(energy);

            if energy < HEARING_THRESHOLD {
                return 0.0;
            }
        }

        energy = apply_distance_attenuation(energy, step.distance_delta);

        if energy < HEARING_THRESHOLD {
            return 0.0;
        }

        previous_blocking = step.blocking;
    }

    energy_to_volume(energy)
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
    fn base_strength_mapping_for_beep() {
        assert_eq!(base_strength(&AudioCue::Beep), BASE_STRENGTH_BEEP);
    }

    #[test]
    fn theoretical_open_distance_is_positive_for_audible_sound() {
        let distance = theoretical_open_distance_for_strength(BASE_STRENGTH_BEEP);

        assert!(distance > 0.0);
        assert!(distance.is_finite());
    }

    #[test]
    fn theoretical_open_distance_zero_when_source_below_threshold() {
        let distance = theoretical_open_distance_for_strength(HEARING_THRESHOLD * 0.5);

        assert_eq!(distance, 0.0);
    }

    #[test]
    fn same_position_returns_full_beep_volume() {
        let grid = open_grid(20, 20);

        let volume = compute_volume(
            &AudioCue::Beep,
            5.5,
            5.5,
            5.5,
            5.5,
            &grid,
        );

        assert_eq!(volume, 1.0);
    }

    #[test]
    fn open_space_volume_decreases_with_distance() {
        let grid = open_grid(100, 100);

        let near = compute_volume(
            &AudioCue::Beep,
            2.5,
            1.5,
            1.5,
            1.5,
            &grid,
        );

        let far = compute_volume(
            &AudioCue::Beep,
            10.5,
            1.5,
            1.5,
            1.5,
            &grid,
        );

        assert!(near > far);
        assert!(far > 0.0);
    }

    #[test]
    fn beyond_theoretical_open_distance_is_inaudible() {
        let grid = open_grid(200, 200);
        let max_distance = theoretical_open_distance_for_strength(BASE_STRENGTH_BEEP);

        let volume = compute_volume(
            &AudioCue::Beep,
            max_distance + 10.0,
            1.5,
            1.5,
            1.5,
            &grid,
        );

        assert_eq!(volume, 0.0);
    }

    #[test]
    fn one_blocker_reduces_volume_below_open_space() {
        let open = open_grid(20, 20);
        let blocked = grid_with_opaque_cells(20, 20, &[(5, 5)]);

        let open_volume = compute_volume(
            &AudioCue::Beep,
            10.5,
            5.5,
            0.5,
            5.5,
            &open,
        );

        let blocked_volume = compute_volume(
            &AudioCue::Beep,
            10.5,
            5.5,
            0.5,
            5.5,
            &blocked,
        );

        assert!(blocked_volume < open_volume);
        assert!(blocked_volume > 0.0);
    }

    #[test]
    fn multiple_blockers_reduce_volume_more_than_one_blocker() {
        let one_blocker = grid_with_opaque_cells(20, 20, &[(5, 5)]);
        let two_blockers = grid_with_opaque_cells(20, 20, &[(5, 5), (8, 5)]);

        let one_volume = compute_volume(
            &AudioCue::Beep,
            10.5,
            5.5,
            0.5,
            5.5,
            &one_blocker,
        );

        let two_volume = compute_volume(
            &AudioCue::Beep,
            10.5,
            5.5,
            0.5,
            5.5,
            &two_blockers,
        );

        assert!(two_volume < one_volume);
    }

    #[test]
    fn enough_blockers_can_make_sound_inaudible() {
        let grid = grid_with_opaque_cells(30, 30, &[(5, 5), (8, 5), (11, 5)]);

        let volume = compute_volume(
            &AudioCue::Beep,
            20.5,
            5.5,
            0.5,
            5.5,
            &grid,
        );

        assert_eq!(volume, 0.0);
    }

    #[test]
    fn thick_contiguous_blocker_counts_as_one_entry() {
        let grid = grid_with_opaque_cells(
            30,
            30,
            &[(5, 5), (6, 5), (7, 5), (8, 5)],
        );

        let steps = trace_audio_ray(0.5, 5.5, 15.5, 5.5, &grid);
        let entries = count_blocker_entries(&steps);

        assert_eq!(entries, 1);
    }

    #[test]
    fn separated_blockers_count_as_multiple_entries() {
        let grid = grid_with_opaque_cells(
            30,
            30,
            &[(5, 5), (8, 5)],
        );

        let steps = trace_audio_ray(0.5, 5.5, 15.5, 5.5, &grid);
        let entries = count_blocker_entries(&steps);

        assert_eq!(entries, 2);
    }

    #[test]
    fn starting_inside_blocker_does_not_immediately_apply_entry_penalty() {
        let grid = grid_with_opaque_cells(
            20,
            20,
            &[(5, 5), (6, 5)],
        );

        let volume = compute_volume(
            &AudioCue::Beep,
            10.5,
            5.5,
            5.5,
            5.5,
            &grid,
        );

        assert!(volume > 0.0);
    }

    #[test]
    fn output_is_deterministic() {
        let grid = grid_with_opaque_cells(30, 30, &[(5, 5), (8, 5)]);

        let first = compute_volume(
            &AudioCue::Beep,
            20.5,
            5.5,
            0.5,
            5.5,
            &grid,
        );

        for _ in 0..1000 {
            let value = compute_volume(
                &AudioCue::Beep,
                20.5,
                5.5,
                0.5,
                5.5,
                &grid,
            );

            assert_eq!(value, first);
        }
    }
}
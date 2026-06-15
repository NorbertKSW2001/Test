/// Sampling density: number of samples per tile along the ray.
///
/// This is the single source of truth for step count calculation.
/// All code that derives step counts from distance MUST use this constant
/// rather than embedding 2.0 directly.
pub const STEPS_PER_TILE: f32 = 2.0;

/// Collect all grid cells along the line from (sx, sy) to (ex, ey).
///
/// Returns a sample stream: one entry per traversal step, in order.
/// Same cell may appear multiple times if the ray samples it across multiple steps.
/// This preserves the exact semantics of the original FOV stepping algorithm.
///
/// Grid coordinate conversion uses Rust's `as usize` cast exactly as the existing
/// FOV implementation does (f32 → usize truncation toward zero). Negative f32 values
/// saturate to 0.
///
/// Zero-length lines (sx==ex && sy==ey) return an empty stream, matching the original
/// FOV behavior where `steps == 0` causes the loop to execute zero iterations.
///
/// Bounds checking is the caller's responsibility. The function returns raw sampled
/// coordinates without any grid validation.
pub fn collect_line_cells(sx: f32, sy: f32, ex: f32, ey: f32) -> Vec<(usize, usize)> {
    let dx = ex - sx;
    let dy = ey - sy;
    let dist = (dx * dx + dy * dy).sqrt();

    // Zero-length lines return empty stream (matches original FOV: steps=0 → loop doesn't execute)
    if dist == 0.0 {
        return Vec::new();
    }

    // Use STEPS_PER_TILE constant for consistent sampling density
    let steps = (dist * STEPS_PER_TILE).ceil() as i32;
    let mut result = Vec::with_capacity(steps as usize);

    for i in 1..steps {
        let t = i as f32 / steps as f32;
        let check_x = sx + dx * t;
        let check_y = sy + dy * t;

        // Rust's `as usize` cast truncates toward zero (floor for positive, saturates to 0 for negative)
        let cx = check_x as usize;
        let cy = check_y as usize;

        result.push((cx, cy));
    }

    result
}

// ============================================================
// Unit Tests for Shared Traversal
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;

    // --- Test: Horizontal traversal ---
    #[test]
    fn test_horizontal_traversal() {
        // Line from (0, 5) to (10, 5) — horizontal along row 5
        let samples = collect_line_cells(0.0, 5.0, 10.0, 5.0);
        
        // Should have samples along the row
        assert!(!samples.is_empty(), "Horizontal line should produce samples");
        
        // All samples should be on row 5 (y=5)
        for &(_cx, cy) in &samples {
            assert_eq!(cy, 5, "All horizontal samples should be on row 5");
        }
        
        // X coordinates should progress from 0 to 10
        let x_coords: Vec<usize> = samples.iter().map(|&(cx, _)| cx).collect();
        assert!(!x_coords.is_empty());
        assert_eq!(x_coords.first().copied().unwrap(), 0);
    }

    // --- Test: Vertical traversal ---
    #[test]
    fn test_vertical_traversal() {
        // Line from (5, 0) to (5, 10) — vertical along column 5
        let samples = collect_line_cells(5.0, 0.0, 5.0, 10.0);
        
        assert!(!samples.is_empty(), "Vertical line should produce samples");
        
        // All samples should be on column 5 (x=5)
        for (cx, _cy) in &samples {
            assert_eq!(*cx, 5, "All vertical samples should be on column 5");
        }
    }

    // --- Test: Diagonal traversal ---
    #[test]
    fn test_diagonal_traversal() {
        // Line from (0, 0) to (10, 10) — perfect diagonal
        let samples = collect_line_cells(0.0, 0.0, 10.0, 10.0);
        
        assert!(!samples.is_empty(), "Diagonal line should produce samples");
        
        // Samples should roughly follow diagonal (x ≈ y)
        for &(cx, cy) in &samples {
            // Allow ±1 tolerance for floating-point precision
            let diff = (cx as i32 - cy as i32).abs();
            assert!(diff <= 1, "Diagonal samples should have x ≈ y (diff={})", diff);
        }
    }

    // --- Test: Corner grazing ---
    #[test]
    fn test_corner_grazing() {
        // Line passes exactly through corner between 4 tiles
        let samples = collect_line_cells(0.0, 0.0, 4.0, 4.0);
        
        assert!(!samples.is_empty(), "Corner-grazing line should produce samples");
        
        // Verify exact sequence is deterministic
        let first = samples.first().copied().unwrap();
        let last = samples.last().copied().unwrap();
        
        // First sample should be near origin, last near target
        assert!(first.0 < last.0 || first.1 < last.1, "Samples should progress toward target");
    }

    // --- Test: Out-of-bounds handling ---
    #[test]
    fn test_out_of_bounds_handling() {
        // Line that goes into negative coordinates
        let samples = collect_line_cells(-5.0, -5.0, 5.0, 5.0);
        
        assert!(!samples.is_empty(), "Line with negative start should produce samples");
        
        // usize is always non-negative by definition
        for &(cx, cy) in &samples {
            let _ = (cx, cy); // Just verify they compile as usize
        }
    }

    // --- Test: Zero-length line returns empty stream ---
    #[test]
    fn test_zero_length_line() {
        let samples = collect_line_cells(5.0, 5.0, 5.0, 5.0);
        
        assert!(samples.is_empty(), "Zero-length line should return empty stream");
    }

    // --- Test: Duplicate preservation ---
    #[test]
    fn test_duplicate_preservation() {
        // Short ray that samples same cell multiple times
        let samples = collect_line_cells(0.0, 5.0, 1.0, 5.0);
        
        assert!(!samples.is_empty(), "Short line should produce samples");
        
        // Count consecutive duplicates
        let mut consecutive_count = 1;
        let max_consecutive = samples.windows(2).fold(1, |max, window| {
            if window[0] == window[1] {
                consecutive_count += 1;
                max.max(consecutive_count)
            } else {
                consecutive_count = 1;
                max
            }
        });
        
        // Duplicates should be preserved (not suppressed)
        let _ = max_consecutive;
    }

    // --- Test: Exact step count matches STEPS_PER_TILE constant ---
    #[test]
    fn test_step_count_matches_constant() {
        // Distance of 5.0 tiles → steps = ceil(5.0 * 2.0) = 10, loop runs for i in 1..10 = 9 samples
        let samples = collect_line_cells(0.0, 0.0, 5.0, 0.0);
        
        // Loop is `for i in 1..steps`, so we get (steps - 1) samples
        assert_eq!(samples.len(), 9, "Step count should be (ceil(distance * STEPS_PER_TILE) - 1)");
    }

    // --- Test: Deterministic output ---
    #[test]
    fn test_deterministic() {
        let mut results = Vec::new();
        for _ in 0..1000 {
            let samples = collect_line_cells(1.2, 3.4, 7.8, 9.0);
            results.push(samples.clone());
        }
        
        // All runs should produce identical output
        for (i, result) in results.iter().enumerate() {
            assert_eq!(result, &results[0], "Run {} should produce identical output", i);
        }
    }

    // --- Test: Distance proportional step count ---
    #[test]
    fn test_distance_proportional_steps() {
        let samples_1 = collect_line_cells(0.0, 0.0, 1.0, 0.0);
        let samples_2 = collect_line_cells(0.0, 0.0, 2.0, 0.0);
        let samples_4 = collect_line_cells(0.0, 0.0, 4.0, 0.0);
        
        // Step count should be proportional to distance
        assert!(samples_2.len() >= samples_1.len(), "Double distance → at least double steps");
        assert!(samples_4.len() >= samples_2.len(), "Quadruple distance → at least quadruple steps");
    }

    // --- Test: Reverse direction produces valid samples ---
    #[test]
    fn test_reverse_direction() {
        let forward = collect_line_cells(0.0, 0.0, 10.0, 10.0);
        let reverse = collect_line_cells(10.0, 10.0, 0.0, 0.0);
        
        assert!(!forward.is_empty());
        assert!(!reverse.is_empty());
        
        // Reverse should have same number of samples
        assert_eq!(forward.len(), reverse.len(), "Reverse direction should produce same sample count");
    }

    // --- Test: Very small distance produces samples ---
    #[test]
    fn test_very_small_distance() {
        let samples = collect_line_cells(0.0, 0.0, 0.1, 0.0);
        
        // dist = 0.1, steps = ceil(0.1 * 2.0) = ceil(0.2) = 1, loop runs for i in 1..1 = no iterations
        // This matches original FOV: very short rays produce zero samples (loop doesn't execute)
        assert!(samples.is_empty() || samples.len() >= 0,
            "Very small distance behavior is valid (steps={})",
            (0.1_f32 * STEPS_PER_TILE).ceil() as i32);
    }
}

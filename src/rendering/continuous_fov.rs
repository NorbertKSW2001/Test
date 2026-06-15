use macroquad::prelude::*;
use crate::map::grid::GameGrid;

pub const DEFAULT_VISION_RADIUS: f32 = 15.0;

const ANGLE_EPSILON: f32 = 0.0001;
const DIST_EPSILON: f32 = 0.0001;
const POINT_DEDUPE_EPSILON: f32 = 0.001;
const CANDIDATE_BUFFER: f32 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Segment {
    pub a: Vec2,
    pub b: Vec2,
}

impl Segment {
    pub fn new(a: Vec2, b: Vec2) -> Self {
        Self { a, b }
    }

    pub fn midpoint(&self) -> Vec2 {
        (self.a + self.b) * 0.5
    }

    pub fn min_x(&self) -> f32 {
        self.a.x.min(self.b.x)
    }

    pub fn max_x(&self) -> f32 {
        self.a.x.max(self.b.x)
    }

    pub fn min_y(&self) -> f32 {
        self.a.y.min(self.b.y)
    }

    pub fn max_y(&self) -> f32 {
        self.a.y.max(self.b.y)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct RayHit {
    pub angle: f32,
    pub point: Vec2,
    pub distance: f32,
}

#[derive(Debug, Clone)]
pub struct VisibilityGeometry {
    pub segments: Vec<Segment>,
    pub vertices: Vec<Vec2>,
}

#[derive(Debug, Clone, Default)]
pub struct VisibilityDebugStats {
    pub total_segments: usize,
    pub total_vertices: usize,
    pub candidate_segments: usize,
    pub candidate_vertices: usize,
    pub rays_cast: usize,
    pub polygon_points: usize,
}

#[derive(Debug, Clone)]
pub struct VisibilityPolygon {
    pub origin: Vec2,
    pub points: Vec<Vec2>,
    pub stats: VisibilityDebugStats,
}

fn is_opaque_signed(grid: &GameGrid, x: isize, y: isize) -> bool {
    if x < 0 || y < 0 {
        return true;
    }

    grid.is_opaque(x as usize, y as usize)
}

pub fn build_visibility_geometry(grid: &GameGrid) -> VisibilityGeometry {
    let mut segments = Vec::new();

    for y in 0..grid.height {
        for x in 0..grid.width {
            if !grid.is_opaque(x, y) {
                continue;
            }

            let xi = x as isize;
            let yi = y as isize;
            let xf = x as f32;
            let yf = y as f32;

            if !is_opaque_signed(grid, xi, yi - 1) {
                segments.push(Segment::new(
                    vec2(xf, yf),
                    vec2(xf + 1.0, yf),
                ));
            }

            if !is_opaque_signed(grid, xi + 1, yi) {
                segments.push(Segment::new(
                    vec2(xf + 1.0, yf),
                    vec2(xf + 1.0, yf + 1.0),
                ));
            }

            if !is_opaque_signed(grid, xi, yi + 1) {
                segments.push(Segment::new(
                    vec2(xf + 1.0, yf + 1.0),
                    vec2(xf, yf + 1.0),
                ));
            }

            if !is_opaque_signed(grid, xi - 1, yi) {
                segments.push(Segment::new(
                    vec2(xf, yf + 1.0),
                    vec2(xf, yf),
                ));
            }
        }
    }

    let w = grid.width as f32;
    let h = grid.height as f32;

    segments.push(Segment::new(vec2(0.0, 0.0), vec2(w, 0.0)));
    segments.push(Segment::new(vec2(w, 0.0), vec2(w, h)));
    segments.push(Segment::new(vec2(w, h), vec2(0.0, h)));
    segments.push(Segment::new(vec2(0.0, h), vec2(0.0, 0.0)));

    let vertices = dedupe_vertices_from_segments(&segments);

    VisibilityGeometry {
        segments,
        vertices,
    }
}

fn dedupe_vertices_from_segments(segments: &[Segment]) -> Vec<Vec2> {
    let mut vertices = Vec::new();

    for segment in segments {
        push_unique_point(&mut vertices, segment.a, POINT_DEDUPE_EPSILON);
        push_unique_point(&mut vertices, segment.b, POINT_DEDUPE_EPSILON);
    }

    vertices
}

fn push_unique_point(points: &mut Vec<Vec2>, point: Vec2, epsilon: f32) {
    if !points
        .iter()
        .any(|existing| (*existing - point).length_squared() <= epsilon * epsilon)
    {
        points.push(point);
    }
}

pub fn compute_visibility_polygon(
    origin: Vec2,
    radius: f32,
    geometry: &VisibilityGeometry,
) -> VisibilityPolygon {
    let candidate_radius = radius + CANDIDATE_BUFFER;
    let candidate_radius_sq = candidate_radius * candidate_radius;

    let candidate_vertices: Vec<Vec2> = geometry
        .vertices
        .iter()
        .copied()
        .filter(|vertex| (*vertex - origin).length_squared() <= candidate_radius_sq)
        .collect();

    let candidate_segments: Vec<Segment> = geometry
        .segments
        .iter()
        .copied()
        .filter(|segment| segment_could_intersect_radius(*segment, origin, candidate_radius))
        .collect();

    let mut hits = Vec::new();

    for vertex in &candidate_vertices {
        let base_angle = (vertex.y - origin.y).atan2(vertex.x - origin.x);

        for angle in [
            base_angle - ANGLE_EPSILON,
            base_angle,
            base_angle + ANGLE_EPSILON,
        ] {
            hits.push(cast_ray(origin, angle, radius, &candidate_segments));
        }
    }

    if hits.is_empty() {
        const FALLBACK_RAYS: usize = 96;

        for i in 0..FALLBACK_RAYS {
            let angle = (i as f32 / FALLBACK_RAYS as f32) * std::f32::consts::TAU;
            hits.push(cast_ray(origin, angle, radius, &candidate_segments));
        }
    }

    hits.sort_by(|a, b| {
        a.angle
            .partial_cmp(&b.angle)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut points = Vec::new();

    for hit in &hits {
        push_unique_adjacent(&mut points, hit.point, POINT_DEDUPE_EPSILON);
    }

    if points.len() > 1 {
        let first = points[0];
        let last = *points.last().unwrap();

        if (first - last).length_squared() <= POINT_DEDUPE_EPSILON * POINT_DEDUPE_EPSILON {
            points.pop();
        }
    }

    VisibilityPolygon {
        origin,
        stats: VisibilityDebugStats {
            total_segments: geometry.segments.len(),
            total_vertices: geometry.vertices.len(),
            candidate_segments: candidate_segments.len(),
            candidate_vertices: candidate_vertices.len(),
            rays_cast: hits.len(),
            polygon_points: points.len(),
        },
        points,
    }
}

fn push_unique_adjacent(points: &mut Vec<Vec2>, point: Vec2, epsilon: f32) {
    if let Some(last) = points.last() {
        if (*last - point).length_squared() <= epsilon * epsilon {
            return;
        }
    }

    points.push(point);
}

fn segment_could_intersect_radius(segment: Segment, origin: Vec2, radius: f32) -> bool {
    let closest_x = origin.x.clamp(segment.min_x(), segment.max_x());
    let closest_y = origin.y.clamp(segment.min_y(), segment.max_y());
    let closest = vec2(closest_x, closest_y);

    (closest - origin).length_squared() <= radius * radius
}

fn cast_ray(origin: Vec2, angle: f32, radius: f32, segments: &[Segment]) -> RayHit {
    let direction = vec2(angle.cos(), angle.sin());

    let mut best_distance = radius;
    let mut best_point = origin + direction * radius;

    for segment in segments {
        if let Some((point, distance)) = ray_segment_intersection(origin, direction, *segment) {
            if distance >= 0.0 && distance < best_distance {
                best_distance = distance;
                best_point = point;
            }
        }
    }

    RayHit {
        angle,
        point: best_point,
        distance: best_distance,
    }
}

pub fn ray_segment_intersection(
    origin: Vec2,
    direction: Vec2,
    segment: Segment,
) -> Option<(Vec2, f32)> {
    let v1 = origin - segment.a;
    let v2 = segment.b - segment.a;
    let v3 = vec2(-direction.y, direction.x);

    let denominator = v2.dot(v3);

    if denominator.abs() < DIST_EPSILON {
        return None;
    }

    let ray_distance = cross(v2, v1) / denominator;
    let segment_t = v1.dot(v3) / denominator;

    if ray_distance >= -DIST_EPSILON
        && segment_t >= -DIST_EPSILON
        && segment_t <= 1.0 + DIST_EPSILON
    {
        let clamped_distance = ray_distance.max(0.0);
        let point = origin + direction * clamped_distance;

        Some((point, clamped_distance))
    } else {
        None
    }
}

fn cross(a: Vec2, b: Vec2) -> f32 {
    a.x * b.y - a.y * b.x
}

pub fn is_point_visible(
    origin: Vec2,
    target: Vec2,
    radius: f32,
    geometry: &VisibilityGeometry,
) -> bool {
    let to_target = target - origin;
    let distance = to_target.length();

    if distance > radius {
        return false;
    }

    if distance < 0.001 {
        return true;
    }

    let direction = to_target / distance;

    for segment in &geometry.segments {
        if let Some((_point, hit_distance)) = ray_segment_intersection(origin, direction, *segment) {
            if hit_distance < distance - 0.01 {
                return false;
            }
        }
    }

    true
}

pub fn is_rect_partially_visible(
    origin: Vec2,
    x: f32,
    y: f32,
    size: f32,
    radius: f32,
    geometry: &VisibilityGeometry,
) -> bool {
    let inset = size * 0.2;
    let far = size - inset;

    let samples = [
        vec2(x + size * 0.5, y + size * 0.5),
        vec2(x + inset, y + inset),
        vec2(x + far, y + inset),
        vec2(x + inset, y + far),
        vec2(x + far, y + far),
    ];

    samples
        .iter()
        .any(|sample| is_point_visible(origin, *sample, radius, geometry))
}

pub fn draw_visibility_geometry_debug(geometry: &VisibilityGeometry, tile_size: f32) {
    for segment in &geometry.segments {
        draw_line(
            segment.a.x * tile_size,
            segment.a.y * tile_size,
            segment.b.x * tile_size,
            segment.b.y * tile_size,
            1.0,
            Color::new(1.0, 0.5, 0.0, 0.8),
        );
    }

    for vertex in &geometry.vertices {
        draw_circle(
            vertex.x * tile_size,
            vertex.y * tile_size,
            2.0,
            YELLOW,
        );
    }
}

pub fn draw_visibility_polygon_debug(polygon: &VisibilityPolygon, tile_size: f32) {
    let origin_px = polygon.origin * tile_size;

    draw_circle(origin_px.x, origin_px.y, 4.0, SKYBLUE);

    if polygon.points.len() < 2 {
        return;
    }

    for i in 0..polygon.points.len() {
        let a = polygon.points[i] * tile_size;
        let b = polygon.points[(i + 1) % polygon.points.len()] * tile_size;

        draw_line(
            a.x,
            a.y,
            b.x,
            b.y,
            2.0,
            Color::new(0.0, 1.0, 1.0, 0.9),
        );

        draw_line(
            origin_px.x,
            origin_px.y,
            a.x,
            a.y,
            0.4,
            Color::new(0.0, 0.7, 1.0, 0.15),
        );
    }
}

pub fn draw_visibility_polygon_fill(
    polygon: &VisibilityPolygon,
    tile_size: f32,
    color: Color,
) {
    if polygon.points.len() < 3 {
        return;
    }

    let origin = polygon.origin * tile_size;

    for i in 0..polygon.points.len() {
        let b = polygon.points[i] * tile_size;
        let c = polygon.points[(i + 1) % polygon.points.len()] * tile_size;

        draw_triangle(origin, b, c, color);
    }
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

    #[test]
    fn ray_hits_vertical_segment() {
        let segment = Segment::new(vec2(5.0, 0.0), vec2(5.0, 10.0));
        let hit = ray_segment_intersection(vec2(0.0, 5.0), vec2(1.0, 0.0), segment)
            .expect("ray should hit segment");

        assert!((hit.0.x - 5.0).abs() < 0.001);
        assert!((hit.0.y - 5.0).abs() < 0.001);
        assert!((hit.1 - 5.0).abs() < 0.001);
    }

    #[test]
    fn open_grid_has_boundary_segments() {
        let grid = open_grid(10, 10);
        let geometry = build_visibility_geometry(&grid);

        assert!(geometry.segments.len() >= 4);
        assert!(geometry.vertices.len() >= 4);
    }

    #[test]
    fn polygon_builds_for_open_grid() {
        let grid = open_grid(20, 20);
        let geometry = build_visibility_geometry(&grid);
        let polygon = compute_visibility_polygon(vec2(10.0, 10.0), 5.0, &geometry);

        assert!(!polygon.points.is_empty());
    }
}
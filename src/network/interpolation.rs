use std::collections::{HashMap, VecDeque};

use crate::network::ids::{NetworkEntityId, NetworkTick};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NetworkTransformSample {
    pub tick: NetworkTick,
    pub received_time_seconds: f32,
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InterpolatedTransform {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone)]
pub struct NetworkTransformInterpolator {
    samples: VecDeque<NetworkTransformSample>,
    interpolation_delay_seconds: f32,
    snap_distance: f32,
    max_samples: usize,
}

#[derive(Debug, Clone)]
pub struct NetworkInterpolationSet {
    interpolators: HashMap<NetworkEntityId, NetworkTransformInterpolator>,
    interpolation_delay_seconds: f32,
    snap_distance: f32,
    max_samples: usize,
}

impl Default for NetworkInterpolationSet {
    fn default() -> Self {
        Self::new(
            DEFAULT_INTERPOLATION_DELAY_SECONDS,
            DEFAULT_SNAP_DISTANCE,
            DEFAULT_MAX_SAMPLES,
        )
    }
}

pub const DEFAULT_INTERPOLATION_DELAY_SECONDS: f32 = 0.10;
pub const DEFAULT_SNAP_DISTANCE: f32 = 4.0;
pub const DEFAULT_MAX_SAMPLES: usize = 32;

impl NetworkTransformInterpolator {
    pub fn new(
        interpolation_delay_seconds: f32,
        snap_distance: f32,
        max_samples: usize,
    ) -> Self {
        Self {
            samples: VecDeque::new(),
            interpolation_delay_seconds,
            snap_distance,
            max_samples: max_samples.max(2),
        }
    }

    pub fn push_sample(&mut self, sample: NetworkTransformSample) {
        if let Some(last) = self.samples.back() {
            if sample.tick.value() < last.tick.value() {
                return;
            }

            if sample.tick == last.tick {
                return;
            }

            let distance = distance_between(last.x, last.y, sample.x, sample.y);

            if distance >= self.snap_distance {
                self.samples.clear();
            }
        }

        self.samples.push_back(sample);

        while self.samples.len() > self.max_samples {
            self.samples.pop_front();
        }
    }

    pub fn sample(&self, now_seconds: f32) -> Option<InterpolatedTransform> {
        if self.samples.is_empty() {
            return None;
        }

        let render_time = now_seconds - self.interpolation_delay_seconds;

        if self.samples.len() == 1 {
            let only = self.samples.front()?;

            return Some(InterpolatedTransform {
                x: only.x,
                y: only.y,
            });
        }

        let first = self.samples.front()?;
        let last = self.samples.back()?;

        if render_time <= first.received_time_seconds {
            return Some(InterpolatedTransform {
                x: first.x,
                y: first.y,
            });
        }

        if render_time >= last.received_time_seconds {
            return Some(InterpolatedTransform {
                x: last.x,
                y: last.y,
            });
        }

        for index in 0..self.samples.len().saturating_sub(1) {
            let a = self.samples[index];
            let b = self.samples[index + 1];

            if render_time >= a.received_time_seconds
                && render_time <= b.received_time_seconds
            {
                let duration = b.received_time_seconds - a.received_time_seconds;

                if duration <= f32::EPSILON {
                    return Some(InterpolatedTransform { x: b.x, y: b.y });
                }

                let t = ((render_time - a.received_time_seconds) / duration).clamp(0.0, 1.0);

                return Some(InterpolatedTransform {
                    x: lerp(a.x, b.x, t),
                    y: lerp(a.y, b.y, t),
                });
            }
        }

        Some(InterpolatedTransform {
            x: last.x,
            y: last.y,
        })
    }

    pub fn clear(&mut self) {
        self.samples.clear();
    }

    pub fn sample_count(&self) -> usize {
        self.samples.len()
    }
}

impl NetworkInterpolationSet {
    pub fn new(
        interpolation_delay_seconds: f32,
        snap_distance: f32,
        max_samples: usize,
    ) -> Self {
        Self {
            interpolators: HashMap::new(),
            interpolation_delay_seconds,
            snap_distance,
            max_samples: max_samples.max(2),
        }
    }

    pub fn push_sample(
        &mut self,
        network_entity_id: NetworkEntityId,
        tick: NetworkTick,
        received_time_seconds: f32,
        x: f32,
        y: f32,
    ) {
        let interpolator = self
            .interpolators
            .entry(network_entity_id)
            .or_insert_with(|| {
                NetworkTransformInterpolator::new(
                    self.interpolation_delay_seconds,
                    self.snap_distance,
                    self.max_samples,
                )
            });

        interpolator.push_sample(NetworkTransformSample {
            tick,
            received_time_seconds,
            x,
            y,
        });
    }

    pub fn sample(
        &self,
        network_entity_id: NetworkEntityId,
        now_seconds: f32,
    ) -> Option<InterpolatedTransform> {
        self.interpolators
            .get(&network_entity_id)?
            .sample(now_seconds)
    }

    pub fn remove_entity(&mut self, network_entity_id: NetworkEntityId) {
        self.interpolators.remove(&network_entity_id);
    }

    pub fn retain_entities(&mut self, active_entities: &[NetworkEntityId]) {
        self.interpolators
            .retain(|entity_id, _| active_entities.contains(entity_id));
    }

    pub fn clear(&mut self) {
        self.interpolators.clear();
    }

    pub fn interpolator_count(&self) -> usize {
        self.interpolators.len()
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn distance_between(ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let dx = bx - ax;
    let dy = by - ay;

    (dx * dx + dy * dy).sqrt()
}
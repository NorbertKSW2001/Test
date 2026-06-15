pub mod engine;
pub mod events;
pub mod propagation;
pub mod traversal;
pub mod voice_io;

use crate::audio::engine::AudioEngine;
use crate::audio::events::{AudioCue, AudioEvent, AudioSourceKind};
use crate::map::grid::GameGrid;

/// Emit a global audio event to the queue.
///
/// Global events are not tied to any spatial position.
pub fn emit_global(queue: &mut Vec<AudioEvent>, cue: AudioCue) {
    queue.push(AudioEvent::global(cue));
}

/// Emit a spatial audio event to the queue at the given position.
///
/// The position should be in world/grid coordinates, not pixels.
/// For actors, prefer centre position rather than top-left actor position.
pub fn emit_spatial(queue: &mut Vec<AudioEvent>, cue: AudioCue, x: f32, y: f32) {
    queue.push(AudioEvent::spatial(cue, x, y));
}

/// Process all pending audio events.
///
/// Global events play at full volume. Spatial events are propagated through the
/// grid using the redesigned energy-based propagation model.
pub fn process_audio_events(
    audio_events: &mut Vec<AudioEvent>,
    audio_engine: &mut AudioEngine,
    listener_x: f32,
    listener_y: f32,
    grid: &GameGrid,
) {
    for event in audio_events.drain(..) {
        let volume = match event.source {
            AudioSourceKind::Global => 1.0,
            AudioSourceKind::Spatial {
                position_x,
                position_y,
            } => propagation::compute_volume(
                &event.cue,
                listener_x,
                listener_y,
                position_x,
                position_y,
                grid,
            ),
        };

        if volume > 0.0 {
            audio_engine.play_cue(event.cue, volume);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emit_global_pushes_global_event() {
        let mut queue = Vec::new();

        emit_global(&mut queue, AudioCue::Beep);

        assert_eq!(queue.len(), 1);
        assert_eq!(queue[0].source, AudioSourceKind::Global);
        assert_eq!(queue[0].cue, AudioCue::Beep);
    }

    #[test]
    fn emit_spatial_pushes_spatial_event() {
        let mut queue = Vec::new();

        emit_spatial(&mut queue, AudioCue::Beep, 5.0, 10.0);

        assert_eq!(queue.len(), 1);
        assert_eq!(
            queue[0].source,
            AudioSourceKind::Spatial {
                position_x: 5.0,
                position_y: 10.0,
            }
        );
        assert_eq!(queue[0].cue, AudioCue::Beep);
    }
}
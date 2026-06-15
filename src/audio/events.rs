#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioCue {
    Beep,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AudioSourceKind {
    Global,
    Spatial {
        position_x: f32,
        position_y: f32,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct AudioEvent {
    pub source: AudioSourceKind,
    pub cue: AudioCue,
}

impl AudioEvent {
    pub(crate) fn global(cue: AudioCue) -> Self {
        AudioEvent {
            source: AudioSourceKind::Global,
            cue,
        }
    }

    pub(crate) fn spatial(cue: AudioCue, x: f32, y: f32) -> Self {
        AudioEvent {
            source: AudioSourceKind::Spatial {
                position_x: x,
                position_y: y,
            },
            cue,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_source_kind_global_derives() {
        let a = AudioSourceKind::Global;
        let b = a;

        assert_eq!(a, b);
        let _ = format!("{:?}", a);
    }

    #[test]
    fn audio_source_kind_spatial_derives() {
        let a = AudioSourceKind::Spatial {
            position_x: 1.0,
            position_y: 2.0,
        };

        let b = AudioSourceKind::Spatial {
            position_x: 1.0,
            position_y: 2.0,
        };

        let c = AudioSourceKind::Spatial {
            position_x: 1.0,
            position_y: 3.0,
        };

        assert_eq!(a, b);
        assert_ne!(a, c);
        let _ = format!("{:?}", a);
    }

    #[test]
    fn audio_event_global() {
        let event = AudioEvent::global(AudioCue::Beep);

        assert_eq!(event.source, AudioSourceKind::Global);
        assert_eq!(event.cue, AudioCue::Beep);
    }

    #[test]
    fn audio_event_spatial() {
        let event = AudioEvent::spatial(AudioCue::Beep, 3.14, -2.5);

        assert_eq!(
            event.source,
            AudioSourceKind::Spatial {
                position_x: 3.14,
                position_y: -2.5
            }
        );

        assert_eq!(event.cue, AudioCue::Beep);
    }
}
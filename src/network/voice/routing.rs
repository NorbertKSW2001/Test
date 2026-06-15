use crate::audio::traversal::{trace_audio_ray, AudioRayStep};
use crate::map::grid::GameGrid;
use crate::network::ids::NetworkPlayerId;

use super::context::{VoiceChatMode, VoiceRoutingPolicy};

const POSITION_EPSILON: f32 = 0.000_001;
const MIN_AUDIBLE_PROXIMITY_GAIN: f32 = 0.000_001;
const MIN_AUDIBLE_FINAL_ROUTE_GAIN: f32 = 0.05;

/// Fraction of voice energy kept each time the sound path enters a separate
/// opaque/blocking region.
///
/// This is deliberately voice-specific rather than reusing the debug beep cue
/// propagation constants. Voice routing needs a simple, testable, mono route
/// gain multiplier.
pub const DEFAULT_VOICE_WALL_ENTRY_KEEP_RATE: f32 = 0.15;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VoiceParticipant {
    pub player_id: NetworkPlayerId,
    pub x: f32,
    pub y: f32,
    pub is_alive: bool,
    pub is_connected: bool,
}

impl VoiceParticipant {
    pub fn new(
        player_id: NetworkPlayerId,
        x: f32,
        y: f32,
        is_alive: bool,
        is_connected: bool,
    ) -> Self {
        Self {
            player_id,
            x,
            y,
            is_alive,
            is_connected,
        }
    }

    pub fn is_ghost(self) -> bool {
        !self.is_alive
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VoiceRouteDecision {
    pub recipient_player_id: NetworkPlayerId,
    pub gain: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct VoiceRouteEnvironment<'a> {
    pub grid: Option<&'a GameGrid>,
}

impl<'a> VoiceRouteEnvironment<'a> {
    pub fn none() -> Self {
        Self { grid: None }
    }

    pub fn grid(grid: &'a GameGrid) -> Self {
        Self { grid: Some(grid) }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VoiceRouteGainBreakdown {
    pub distance_tiles: Option<f32>,
    pub distance_gain: f32,
    pub environment_gain: f32,
    pub final_gain: f32,
}

pub fn route_voice_packet(
    speaker_player_id: NetworkPlayerId,
    participants: &[VoiceParticipant],
    policy: VoiceRoutingPolicy,
) -> Vec<VoiceRouteDecision> {
    route_voice_packet_with_environment(
        speaker_player_id,
        participants,
        policy,
        VoiceRouteEnvironment::none(),
    )
}

pub fn route_voice_packet_with_environment(
    speaker_player_id: NetworkPlayerId,
    participants: &[VoiceParticipant],
    policy: VoiceRoutingPolicy,
    environment: VoiceRouteEnvironment<'_>,
) -> Vec<VoiceRouteDecision> {
    let Some(speaker) = participants
        .iter()
        .copied()
        .find(|participant| participant.player_id == speaker_player_id)
    else {
        return Vec::new();
    };

    if !speaker.is_connected {
        return Vec::new();
    }

    participants
        .iter()
        .copied()
        .filter(|listener| listener.player_id != speaker.player_id)
        .filter(|listener| listener.is_connected)
        .filter(|listener| voice_life_state_allows_route(speaker, *listener, policy))
        .filter_map(|listener| {
            let breakdown =
                voice_route_gain_breakdown_for_listener(speaker, listener, policy, environment)?;
            Some(VoiceRouteDecision {
                recipient_player_id: listener.player_id,
                gain: breakdown.final_gain,
            })
        })
        .collect()
}

pub fn voice_route_gain_breakdown_for_listener(
    speaker: VoiceParticipant,
    listener: VoiceParticipant,
    policy: VoiceRoutingPolicy,
    environment: VoiceRouteEnvironment<'_>,
) -> Option<VoiceRouteGainBreakdown> {
    match policy.mode {
        VoiceChatMode::Disabled => None,
        VoiceChatMode::Global => {
            let distance_tiles = distance_between(speaker.x, speaker.y, listener.x, listener.y);

            Some(VoiceRouteGainBreakdown {
                distance_tiles,
                distance_gain: 1.0,
                environment_gain: 1.0,
                final_gain: 1.0,
            })
        }
        VoiceChatMode::Proximity {
            radius_tiles,
            falloff_start_tiles,
        } => {
            let distance_tiles = distance_between(speaker.x, speaker.y, listener.x, listener.y)?;
            let distance_gain = proximity_gain_for_distance(
                distance_tiles,
                radius_tiles,
                falloff_start_tiles,
            )?;
            let environment_gain = environment_gain_between(
                speaker.x,
                speaker.y,
                listener.x,
                listener.y,
                environment,
            )?;
            let final_gain = audible_final_gain(distance_gain * environment_gain)?;

            Some(VoiceRouteGainBreakdown {
                distance_tiles: Some(distance_tiles),
                distance_gain,
                environment_gain,
                final_gain,
            })
        }
    }
}

fn voice_life_state_allows_route(
    speaker: VoiceParticipant,
    listener: VoiceParticipant,
    policy: VoiceRoutingPolicy,
) -> bool {
    match (speaker.is_alive, listener.is_alive) {
        (true, true) => true,
        (true, false) => policy.ghosts_hear_living,
        (false, false) => true,
        (false, true) => policy.living_hear_ghosts,
    }
}

fn proximity_gain_for_distance(
    distance_tiles: f32,
    radius_tiles: f32,
    falloff_start_tiles: f32,
) -> Option<f32> {
    if !distance_tiles.is_finite() {
        return None;
    }

    let radius_tiles = sanitize_non_negative_finite(radius_tiles)?;
    if radius_tiles <= POSITION_EPSILON {
        return None;
    }

    let falloff_start_tiles = sanitize_non_negative_finite(falloff_start_tiles)
        .unwrap_or(0.0)
        .clamp(0.0, radius_tiles);

    if distance_tiles >= radius_tiles {
        return None;
    }

    if distance_tiles <= falloff_start_tiles {
        return Some(1.0);
    }

    let falloff_span = radius_tiles - falloff_start_tiles;
    if falloff_span <= POSITION_EPSILON {
        return Some(1.0);
    }

    let t = ((distance_tiles - falloff_start_tiles) / falloff_span).clamp(0.0, 1.0);
    let gain = 1.0 - smoothstep(t);
    audible_proximity_gain(gain)
}

fn environment_gain_between(
    speaker_x: f32,
    speaker_y: f32,
    listener_x: f32,
    listener_y: f32,
    environment: VoiceRouteEnvironment<'_>,
) -> Option<f32> {
    if !speaker_x.is_finite()
        || !speaker_y.is_finite()
        || !listener_x.is_finite()
        || !listener_y.is_finite()
    {
        return None;
    }

    let Some(grid) = environment.grid else {
        return Some(1.0);
    };

    let steps = trace_audio_ray(speaker_x, speaker_y, listener_x, listener_y, grid);
    if steps.is_empty() {
        return Some(1.0);
    }

    let blocker_entries = count_blocker_entries(&steps);
    if blocker_entries == 0 {
        return Some(1.0);
    }

    let keep_rate = DEFAULT_VOICE_WALL_ENTRY_KEEP_RATE.clamp(0.0, 1.0);
    let gain = keep_rate.powi(blocker_entries as i32).clamp(0.0, 1.0);

    if gain.is_finite() {
        Some(gain)
    } else {
        None
    }
}

fn count_blocker_entries(steps: &[AudioRayStep]) -> usize {
    if steps.is_empty() {
        return 0;
    }

    let mut previous_blocking = steps[0].blocking;
    let mut entries = 0usize;

    for step in steps.iter().skip(1) {
        if !previous_blocking && step.blocking {
            entries += 1;
        }
        previous_blocking = step.blocking;
    }

    entries
}

fn distance_between(a_x: f32, a_y: f32, b_x: f32, b_y: f32) -> Option<f32> {
    if !a_x.is_finite() || !a_y.is_finite() || !b_x.is_finite() || !b_y.is_finite() {
        return None;
    }

    let dx = a_x - b_x;
    let dy = a_y - b_y;
    let distance = (dx * dx + dy * dy).sqrt();

    if distance.is_finite() {
        Some(distance)
    } else {
        None
    }
}

fn sanitize_non_negative_finite(value: f32) -> Option<f32> {
    if value.is_finite() {
        Some(value.max(0.0))
    } else {
        None
    }
}

fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn audible_proximity_gain(gain: f32) -> Option<f32> {
    if !gain.is_finite() {
        return None;
    }

    let gain = gain.clamp(0.0, 1.0);
    if gain <= MIN_AUDIBLE_PROXIMITY_GAIN {
        None
    } else {
        Some(gain)
    }
}

fn audible_final_gain(gain: f32) -> Option<f32> {
    if !gain.is_finite() {
        return None;
    }

    let gain = gain.clamp(0.0, 1.0);
    if gain < MIN_AUDIBLE_FINAL_ROUTE_GAIN {
        None
    } else {
        Some(gain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::voice::{VoiceGameContext, VoiceRoutingPolicy};

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 0.0001,
            "actual={} expected={}",
            actual,
            expected
        );
    }

    fn id(value: u64) -> NetworkPlayerId {
        NetworkPlayerId::new(value)
    }

    fn participant(
        value: u64,
        x: f32,
        y: f32,
        is_alive: bool,
        is_connected: bool,
    ) -> VoiceParticipant {
        VoiceParticipant::new(id(value), x, y, is_alive, is_connected)
    }

    fn recipients(decisions: &[VoiceRouteDecision]) -> Vec<u64> {
        decisions
            .iter()
            .map(|decision| decision.recipient_player_id.value())
            .collect()
    }

    fn default_proximity_policy() -> VoiceRoutingPolicy {
        VoiceRoutingPolicy {
            mode: VoiceChatMode::Proximity {
                radius_tiles: 8.0,
                falloff_start_tiles: 3.0,
            },
            ghosts_hear_living: true,
            living_hear_ghosts: false,
        }
    }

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
    fn global_routes_to_connected_non_self_participants() {
        let participants = vec![
            participant(1, 0.0, 0.0, true, true),
            participant(2, 100.0, 100.0, true, true),
            participant(3, 0.0, 0.0, true, false),
        ];

        let decisions = route_voice_packet(
            id(1),
            &participants,
            VoiceRoutingPolicy {
                mode: VoiceChatMode::Global,
                ghosts_hear_living: true,
                living_hear_ghosts: false,
            },
        );

        assert_eq!(recipients(&decisions), vec![2]);
        assert_eq!(decisions[0].gain, 1.0);
    }

    #[test]
    fn disabled_routes_to_nobody() {
        let participants = vec![
            participant(1, 0.0, 0.0, true, true),
            participant(2, 1.0, 0.0, true, true),
        ];

        assert!(route_voice_packet(id(1), &participants, VoiceRoutingPolicy::disabled()).is_empty());
    }

    #[test]
    fn proximity_routes_nearby_and_excludes_distant_listeners() {
        let participants = vec![
            participant(1, 0.0, 0.0, true, true),
            participant(2, 2.0, 0.0, true, true),
            participant(3, 20.0, 0.0, true, true),
        ];

        let decisions = route_voice_packet(id(1), &participants, default_proximity_policy());

        assert_eq!(recipients(&decisions), vec![2]);
        assert_eq!(decisions[0].gain, 1.0);
    }

    #[test]
    fn proximity_gain_is_full_inside_falloff_start() {
        let participants = vec![
            participant(1, 0.0, 0.0, true, true),
            participant(2, 3.0, 0.0, true, true),
        ];

        let decisions = route_voice_packet(id(1), &participants, default_proximity_policy());

        assert_eq!(recipients(&decisions), vec![2]);
        assert_close(decisions[0].gain, 1.0);
    }

    #[test]
    fn proximity_gain_falls_off_smoothly_at_midpoint() {
        let participants = vec![
            participant(1, 0.0, 0.0, true, true),
            participant(2, 5.5, 0.0, true, true),
        ];

        let decisions = route_voice_packet(id(1), &participants, default_proximity_policy());

        assert_eq!(recipients(&decisions), vec![2]);
        assert_close(decisions[0].gain, 0.5);
    }

    #[test]
    fn proximity_gain_is_partial_between_falloff_start_and_radius() {
        let participants = vec![
            participant(1, 0.0, 0.0, true, true),
            participant(2, 4.0, 0.0, true, true),
        ];

        let decisions = route_voice_packet(id(1), &participants, default_proximity_policy());

        assert_eq!(recipients(&decisions), vec![2]);
        assert!(decisions[0].gain > 0.0);
        assert!(decisions[0].gain < 1.0);
    }

    #[test]
    fn proximity_excludes_listener_at_or_beyond_radius() {
        for distance in [8.0, 8.1, 20.0] {
            let participants = vec![
                participant(1, 0.0, 0.0, true, true),
                participant(2, distance, 0.0, true, true),
            ];

            let decisions = route_voice_packet(id(1), &participants, default_proximity_policy());

            assert!(
                decisions.is_empty(),
                "distance={} should be out of range",
                distance
            );
        }
    }

    #[test]
    fn proximity_with_zero_or_negative_radius_routes_to_nobody() {
        for radius_tiles in [0.0, -1.0] {
            let participants = vec![
                participant(1, 0.0, 0.0, true, true),
                participant(2, 0.1, 0.0, true, true),
            ];

            let decisions = route_voice_packet(
                id(1),
                &participants,
                VoiceRoutingPolicy {
                    mode: VoiceChatMode::Proximity {
                        radius_tiles,
                        falloff_start_tiles: 0.0,
                    },
                    ghosts_hear_living: true,
                    living_hear_ghosts: false,
                },
            );

            assert!(
                decisions.is_empty(),
                "radius_tiles={} should route to nobody",
                radius_tiles
            );
        }
    }

    #[test]
    fn proximity_clamps_negative_falloff_start_to_zero() {
        let participants = vec![
            participant(1, 0.0, 0.0, true, true),
            participant(2, 2.0, 0.0, true, true),
        ];

        let decisions = route_voice_packet(
            id(1),
            &participants,
            VoiceRoutingPolicy {
                mode: VoiceChatMode::Proximity {
                    radius_tiles: 8.0,
                    falloff_start_tiles: -10.0,
                },
                ghosts_hear_living: true,
                living_hear_ghosts: false,
            },
        );

        assert_eq!(recipients(&decisions), vec![2]);
        assert!(decisions[0].gain > 0.0);
        assert!(decisions[0].gain < 1.0);
    }

    #[test]
    fn proximity_clamps_falloff_start_above_radius_to_radius() {
        let participants = vec![
            participant(1, 0.0, 0.0, true, true),
            participant(2, 7.5, 0.0, true, true),
        ];

        let decisions = route_voice_packet(
            id(1),
            &participants,
            VoiceRoutingPolicy {
                mode: VoiceChatMode::Proximity {
                    radius_tiles: 8.0,
                    falloff_start_tiles: 99.0,
                },
                ghosts_hear_living: true,
                living_hear_ghosts: false,
            },
        );

        assert_eq!(recipients(&decisions), vec![2]);
        assert_eq!(decisions[0].gain, 1.0);
    }

    #[test]
    fn proximity_rejects_invalid_positions_without_nan_gain() {
        let participants = vec![
            participant(1, 0.0, 0.0, true, true),
            participant(2, f32::NAN, 0.0, true, true),
            participant(3, f32::INFINITY, 0.0, true, true),
            participant(4, 1.0, f32::NEG_INFINITY, true, true),
        ];

        let decisions = route_voice_packet(id(1), &participants, default_proximity_policy());

        assert!(decisions.is_empty());
    }

    #[test]
    fn proximity_rejects_invalid_radius_without_nan_gain() {
        for radius_tiles in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let participants = vec![
                participant(1, 0.0, 0.0, true, true),
                participant(2, 1.0, 0.0, true, true),
            ];

            let decisions = route_voice_packet(
                id(1),
                &participants,
                VoiceRoutingPolicy {
                    mode: VoiceChatMode::Proximity {
                        radius_tiles,
                        falloff_start_tiles: 3.0,
                    },
                    ghosts_hear_living: true,
                    living_hear_ghosts: false,
                },
            );

            assert!(
                decisions.is_empty(),
                "radius_tiles={:?} should route to nobody",
                radius_tiles
            );
        }
    }

    #[test]
    fn proximity_treats_invalid_falloff_start_as_zero() {
        for falloff_start_tiles in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let participants = vec![
                participant(1, 0.0, 0.0, true, true),
                participant(2, 2.0, 0.0, true, true),
            ];

            let decisions = route_voice_packet(
                id(1),
                &participants,
                VoiceRoutingPolicy {
                    mode: VoiceChatMode::Proximity {
                        radius_tiles: 8.0,
                        falloff_start_tiles,
                    },
                    ghosts_hear_living: true,
                    living_hear_ghosts: false,
                },
            );

            assert_eq!(recipients(&decisions), vec![2]);
            assert!(decisions[0].gain.is_finite());
            assert!(decisions[0].gain > 0.0);
            assert!(decisions[0].gain < 1.0);
        }
    }

    #[test]
    fn route_gain_is_never_nan_for_valid_route() {
        let participants = vec![
            participant(1, 0.0, 0.0, true, true),
            participant(2, 4.5, 0.0, true, true),
        ];

        let decisions = route_voice_packet(id(1), &participants, default_proximity_policy());

        assert_eq!(decisions.len(), 1);
        assert!(decisions[0].gain.is_finite());
        assert!(!decisions[0].gain.is_nan());
        assert!((0.0..=1.0).contains(&decisions[0].gain));
    }

    #[test]
    fn environment_clear_path_keeps_gain_unchanged() {
        let grid = open_grid(20, 20);
        let participants = vec![
            participant(1, 0.5, 5.5, true, true),
            participant(2, 4.5, 5.5, true, true),
        ];

        let without_environment =
            route_voice_packet(id(1), &participants, default_proximity_policy());
        let with_environment = route_voice_packet_with_environment(
            id(1),
            &participants,
            default_proximity_policy(),
            VoiceRouteEnvironment::grid(&grid),
        );

        assert_eq!(without_environment.len(), 1);
        assert_eq!(with_environment.len(), 1);
        assert_close(with_environment[0].gain, without_environment[0].gain);
    }

    #[test]
    fn environment_one_wall_reduces_proximity_gain() {
        let open = open_grid(20, 20);
        let blocked = grid_with_opaque_cells(20, 20, &[(3, 5)]);
        let participants = vec![
            participant(1, 0.5, 5.5, true, true),
            participant(2, 6.5, 5.5, true, true),
        ];

        let open_decisions = route_voice_packet_with_environment(
            id(1),
            &participants,
            default_proximity_policy(),
            VoiceRouteEnvironment::grid(&open),
        );
        let blocked_decisions = route_voice_packet_with_environment(
            id(1),
            &participants,
            default_proximity_policy(),
            VoiceRouteEnvironment::grid(&blocked),
        );

        assert_eq!(open_decisions.len(), 1);
        assert_eq!(blocked_decisions.len(), 1);
        assert!(blocked_decisions[0].gain < open_decisions[0].gain);
        assert!(blocked_decisions[0].gain > 0.0);
    }

    #[test]
    fn environment_multiple_separated_walls_reduce_more_than_one_wall() {
        let one_wall = grid_with_opaque_cells(20, 20, &[(3, 5)]);
        let two_walls = grid_with_opaque_cells(20, 20, &[(3, 5), (5, 5)]);
        let participants = vec![
            participant(1, 0.5, 5.5, true, true),
            participant(2, 6.5, 5.5, true, true),
        ];

        let one_wall_decisions = route_voice_packet_with_environment(
            id(1),
            &participants,
            default_proximity_policy(),
            VoiceRouteEnvironment::grid(&one_wall),
        );
        let two_wall_decisions = route_voice_packet_with_environment(
            id(1),
            &participants,
            default_proximity_policy(),
            VoiceRouteEnvironment::grid(&two_walls),
        );

        assert_eq!(one_wall_decisions.len(), 1);
        assert_eq!(two_wall_decisions.len(), 1);
        assert!(two_wall_decisions[0].gain < one_wall_decisions[0].gain);
    }

    #[test]
    fn environment_thick_contiguous_wall_counts_as_one_entry() {
        let one_cell_wall = grid_with_opaque_cells(20, 20, &[(3, 5)]);
        let thick_wall = grid_with_opaque_cells(20, 20, &[(3, 5), (4, 5), (5, 5)]);
        let participants = vec![
            participant(1, 0.5, 5.5, true, true),
            participant(2, 7.5, 5.5, true, true),
        ];

        let one_cell_breakdown = voice_route_gain_breakdown_for_listener(
            participants[0],
            participants[1],
            default_proximity_policy(),
            VoiceRouteEnvironment::grid(&one_cell_wall),
        )
        .expect("one-cell wall should still be audible");

        let thick_wall_breakdown = voice_route_gain_breakdown_for_listener(
            participants[0],
            participants[1],
            default_proximity_policy(),
            VoiceRouteEnvironment::grid(&thick_wall),
        )
        .expect("thick contiguous wall should still be audible");

        assert_close(
            thick_wall_breakdown.environment_gain,
            one_cell_breakdown.environment_gain,
        );
    }

    #[test]
    fn environment_can_make_heavily_blocked_route_inaudible() {
        let blocked = grid_with_opaque_cells(30, 30, &[(3, 5), (5, 5), (7, 5), (9, 5), (11, 5)]);
        let participants = vec![
            participant(1, 0.5, 5.5, true, true),
            participant(2, 12.5, 5.5, true, true),
        ];

        let decisions = route_voice_packet_with_environment(
            id(1),
            &participants,
            VoiceRoutingPolicy {
                mode: VoiceChatMode::Proximity {
                    radius_tiles: 20.0,
                    falloff_start_tiles: 1.0,
                },
                ghosts_hear_living: true,
                living_hear_ghosts: false,
            },
            VoiceRouteEnvironment::grid(&blocked),
        );

        assert!(decisions.is_empty());
    }

    #[test]
    fn global_mode_ignores_environment_attenuation() {
        let blocked = grid_with_opaque_cells(20, 20, &[(3, 5), (5, 5), (7, 5), (9, 5)]);
        let participants = vec![
            participant(1, 0.5, 5.5, true, true),
            participant(2, 12.5, 5.5, true, true),
        ];

        let decisions = route_voice_packet_with_environment(
            id(1),
            &participants,
            VoiceRoutingPolicy {
                mode: VoiceChatMode::Global,
                ghosts_hear_living: true,
                living_hear_ghosts: false,
            },
            VoiceRouteEnvironment::grid(&blocked),
        );

        assert_eq!(recipients(&decisions), vec![2]);
        assert_eq!(decisions[0].gain, 1.0);
    }

    #[test]
    fn gain_breakdown_reports_distance_environment_and_final_gain() {
        let blocked = grid_with_opaque_cells(20, 20, &[(3, 5)]);
        let speaker = participant(1, 0.5, 5.5, true, true);
        let listener = participant(2, 6.5, 5.5, true, true);

        let breakdown = voice_route_gain_breakdown_for_listener(
            speaker,
            listener,
            default_proximity_policy(),
            VoiceRouteEnvironment::grid(&blocked),
        )
        .expect("route should be audible");

        assert_close(breakdown.distance_tiles.unwrap(), 6.0);
        assert!(breakdown.distance_gain > 0.0);
        assert!(breakdown.distance_gain < 1.0);
        assert_close(breakdown.environment_gain, DEFAULT_VOICE_WALL_ENTRY_KEEP_RATE);
        assert_close(
            breakdown.final_gain,
            breakdown.distance_gain * breakdown.environment_gain,
        );
    }

    #[test]
    fn match_playing_ghost_speaker_routes_only_to_ghosts() {
        let participants = vec![
            participant(1, 0.0, 0.0, false, true),
            participant(2, 0.0, 0.0, true, true),
            participant(3, 0.0, 0.0, false, true),
        ];

        let decisions = route_voice_packet(
            id(1),
            &participants,
            VoiceRoutingPolicy::for_context(VoiceGameContext::MatchPlaying),
        );

        assert_eq!(recipients(&decisions), vec![3]);
    }

    #[test]
    fn meeting_discussion_ghost_speaker_routes_only_to_ghosts() {
        let participants = vec![
            participant(1, 0.0, 0.0, false, true),
            participant(2, 0.0, 0.0, true, true),
            participant(3, 0.0, 0.0, false, true),
        ];

        let decisions = route_voice_packet(
            id(1),
            &participants,
            VoiceRoutingPolicy::for_context(VoiceGameContext::MeetingDiscussion),
        );

        assert_eq!(recipients(&decisions), vec![3]);
    }

    #[test]
    fn living_speaker_routes_to_living_and_ghosts_until_endgame() {
        let participants = vec![
            participant(1, 0.0, 0.0, true, true),
            participant(2, 0.0, 0.0, true, true),
            participant(3, 0.0, 0.0, false, true),
        ];

        for context in [
            VoiceGameContext::MatchPlaying,
            VoiceGameContext::MeetingDiscussion,
            VoiceGameContext::MeetingResults,
            VoiceGameContext::Verdict,
        ] {
            let decisions = route_voice_packet(
                id(1),
                &participants,
                VoiceRoutingPolicy::for_context(context),
            );

            assert_eq!(recipients(&decisions), vec![2, 3]);
        }
    }

    #[test]
    fn endgame_ghost_speaker_routes_to_living_and_ghosts() {
        let participants = vec![
            participant(1, 0.0, 0.0, false, true),
            participant(2, 0.0, 0.0, true, true),
            participant(3, 0.0, 0.0, false, true),
        ];

        let decisions = route_voice_packet(
            id(1),
            &participants,
            VoiceRoutingPolicy::for_context(VoiceGameContext::EndGame),
        );

        assert_eq!(recipients(&decisions), vec![2, 3]);
        assert_eq!(decisions[0].gain, 1.0);
        assert_eq!(decisions[1].gain, 1.0);
    }

    #[test]
    fn body_reported_routes_no_life_states() {
        let participants = vec![
            participant(1, 0.0, 0.0, true, true),
            participant(2, 0.0, 0.0, true, true),
            participant(3, 0.0, 0.0, false, true),
        ];

        for speaker in [1, 3] {
            assert!(
                route_voice_packet(
                    id(speaker),
                    &participants,
                    VoiceRoutingPolicy::for_context(VoiceGameContext::BodyReported)
                )
                .is_empty()
            );
        }
    }

    #[test]
    fn unknown_or_disconnected_speaker_routes_to_nobody() {
        let participants = vec![
            participant(1, 0.0, 0.0, true, false),
            participant(2, 0.0, 0.0, true, true),
        ];

        assert!(
            route_voice_packet(
                id(1),
                &participants,
                VoiceRoutingPolicy::for_context(VoiceGameContext::MeetingDiscussion)
            )
            .is_empty()
        );

        assert!(
            route_voice_packet(
                id(99),
                &participants,
                VoiceRoutingPolicy::for_context(VoiceGameContext::MeetingDiscussion)
            )
            .is_empty()
        );
    }

    #[test]
    fn disconnected_listener_is_excluded() {
        let participants = vec![
            participant(1, 0.0, 0.0, true, true),
            participant(2, 0.0, 0.0, true, false),
            participant(3, 0.0, 0.0, true, true),
        ];

        let decisions = route_voice_packet(
            id(1),
            &participants,
            VoiceRoutingPolicy::for_context(VoiceGameContext::MeetingDiscussion),
        );

        assert_eq!(recipients(&decisions), vec![3]);
    }

    #[test]
    fn speaker_never_routes_to_self() {
        let participants = vec![participant(1, 0.0, 0.0, true, true)];

        let decisions = route_voice_packet(
            id(1),
            &participants,
            VoiceRoutingPolicy::for_context(VoiceGameContext::MeetingDiscussion),
        );

        assert!(decisions.is_empty());
    }

    #[test]
    fn participant_is_ghost_returns_inverse_of_alive_state() {
        assert!(!participant(1, 0.0, 0.0, true, true).is_ghost());
        assert!(participant(1, 0.0, 0.0, false, true).is_ghost());
    }

    #[test]
    fn smoothstep_clamps_input() {
        assert_close(smoothstep(-1.0), 0.0);
        assert_close(smoothstep(0.0), 0.0);
        assert_close(smoothstep(0.5), 0.5);
        assert_close(smoothstep(1.0), 1.0);
        assert_close(smoothstep(2.0), 1.0);
    }
}
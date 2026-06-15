use crate::entities::id::EntityId;
use crate::entities::life_state::LifeState;
use crate::entities::vote_target::VoteTarget;
use crate::entities::vote_tally::VoteTally;

#[derive(Default, PartialEq, Debug, Clone, Copy)]
pub enum AppState {
    #[default]
    MainMenu,
    Lobby,
    InMatch,
}

#[derive(Default, PartialEq, Debug, Clone, Copy)]
pub enum SharedOverlayState {
    #[default]
    None,
    Settings,
    RoleSettings,
}

impl SharedOverlayState {
    pub fn is_open(&self) -> bool {
        !matches!(self, SharedOverlayState::None)
    }

    pub fn is_settings(&self) -> bool {
        matches!(self, SharedOverlayState::Settings)
    }

    pub fn is_role_settings(&self) -> bool {
        matches!(self, SharedOverlayState::RoleSettings)
    }
}

#[derive(Default, PartialEq, Debug)]
pub enum MatchState {
    #[default]
    Playing,
    BodyReported(BodyReportedState),
    Meeting(MeetingState),
    Verdict(VerdictState),
    EndGame(EndGameState),
}

#[derive(PartialEq, Debug)]
pub struct BodyReportedState {
    pub reporter_id: EntityId,
    pub corpse_id: EntityId,
    pub timer_remaining: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeetingPhase {
    Discussion,
    Results,
}

impl MeetingPhase {
    pub fn is_discussion(&self) -> bool {
        matches!(self, MeetingPhase::Discussion)
    }
}

#[derive(PartialEq, Debug)]
pub struct MeetingState {
    pub timer_remaining: f32,
    pub phase: MeetingPhase,
    pub selected_vote: Option<VoteTarget>,
    pub vote_tally: Option<VoteTally>,
}

impl MeetingState {
    pub fn freeze_votes(&mut self) -> bool {
        if matches!(self.phase, MeetingPhase::Results) || self.vote_tally.is_some() {
            return false;
        }

        let final_vote = match self.selected_vote {
            Some(v) => v,
            None => VoteTarget::Skip,
        };

        let mut tally = VoteTally::default();

        match final_vote {
            VoteTarget::Skip => {
                tally.skip_votes = 1;
            }
            VoteTarget::Player(id) => {
                tally.player_votes.insert(id, 1);
            }
        }

        self.vote_tally = Some(tally);
        self.phase = MeetingPhase::Results;
        self.timer_remaining = 5.0;

        println!(
            "[MEETING] Votes frozen. Tally: skip={}, player_votes={:?}",
            self.vote_tally.as_ref().unwrap().skip_votes,
            self.vote_tally.as_ref().unwrap().player_votes
        );

        true
    }

    pub fn is_discussion_active(&self) -> bool {
        matches!(self.phase, MeetingPhase::Discussion)
    }
}

#[derive(PartialEq, Debug)]
pub struct VerdictState {
    pub timer_remaining: f32,
    pub outcome: crate::entities::meeting_outcome::MeetingOutcome,
}

#[derive(PartialEq, Debug)]
pub struct EndGameState {
    pub outcome: crate::systems::victory::VictoryOutcome,
}

#[derive(Default, PartialEq, Debug)]
pub enum OverlayState {
    #[default]
    None,
    Activity,
}

pub fn enter_body_reported(reporter_id: EntityId, corpse_id: EntityId) -> MatchState {
    println!(
        "[MEETING] Entering BodyReported state (reporter={}, corpse={})",
        reporter_id,
        corpse_id
    );

    MatchState::BodyReported(BodyReportedState {
        reporter_id,
        corpse_id,
        timer_remaining: 3.0,
    })
}

pub fn enter_meeting() -> MatchState {
    println!("[MEETING] Entering Meeting state");

    MatchState::Meeting(MeetingState {
        timer_remaining: 10.0,
        phase: MeetingPhase::Discussion,
        selected_vote: None,
        vote_tally: None,
    })
}

pub fn enter_meeting_results() -> MatchState {
    println!("[MEETING] Meeting transitioning to Results phase");

    MatchState::Meeting(MeetingState {
        timer_remaining: 5.0,
        phase: MeetingPhase::Results,
        selected_vote: None,
        vote_tally: None,
    })
}

pub fn enter_playing() -> MatchState {
    println!("[MEETING] Returning to Playing state");
    MatchState::Playing
}

pub fn resolve_vote(
    tally: &VoteTally,
) -> crate::entities::meeting_outcome::MeetingOutcome {
    if tally.player_votes.is_empty() {
        return crate::entities::meeting_outcome::MeetingOutcome::NoElimination;
    }

    let max_player_votes = *tally.player_votes.values().max().unwrap_or(&0);

    if tally.skip_votes >= max_player_votes {
        return crate::entities::meeting_outcome::MeetingOutcome::NoElimination;
    }

    let tied_players: Vec<EntityId> = tally
        .player_votes
        .iter()
        .filter(|&(_, &count)| count == max_player_votes)
        .map(|(&id, _)| id)
        .collect();

    if tied_players.len() != 1 {
        return crate::entities::meeting_outcome::MeetingOutcome::NoElimination;
    }

    crate::entities::meeting_outcome::MeetingOutcome::Eliminated(tied_players[0])
}

pub fn apply_meeting_outcome(
    outcome: crate::entities::meeting_outcome::MeetingOutcome,
    entity_manager: &mut crate::entities::entity_manager::EntityManager,
    local_player_id: crate::entities::id::EntityId,
) {
    match outcome {
        crate::entities::meeting_outcome::MeetingOutcome::NoElimination => {}

        crate::entities::meeting_outcome::MeetingOutcome::Eliminated(player_id) => {
            if player_id != local_player_id {
                if let Some(player) = entity_manager.get_player_mut(player_id) {
                    player.life_state = LifeState::Ghost;
                    println!(
                        "[MEETING] Player {} was voted out (life_state -> Ghost)",
                        player_id
                    );
                } else {
                    println!(
                        "[MEETING] Warning: Player {} not found for elimination",
                        player_id
                    );
                }
            } else if let Some(player) = entity_manager.get_player_mut(local_player_id) {
                player.life_state = LifeState::Ghost;
                println!("[MEETING] You were voted out (life_state -> Ghost)");
            }
        }
    }
}

pub fn enter_verdict(
    outcome: crate::entities::meeting_outcome::MeetingOutcome,
) -> MatchState {
    println!(
        "[MEETING] Entering Verdict state with outcome: {:?}",
        outcome
    );

    MatchState::Verdict(VerdictState {
        timer_remaining: 5.0,
        outcome,
    })
}

pub fn enter_end_game(
    outcome: crate::systems::victory::VictoryOutcome,
) -> MatchState {
    println!(
        "[ENDGAME] Entering EndGame state with outcome: {:?}",
        outcome
    );

    MatchState::EndGame(EndGameState { outcome })
}

pub fn schedule_victory_transition(
    pending_transition: &mut Option<MatchState>,
    entity_manager: &crate::entities::entity_manager::EntityManager,
    config: crate::systems::victory::VictoryConfig,
) {
    if pending_transition.is_some() {
        return;
    }

    if let Some(outcome) = crate::systems::victory::check_victory(entity_manager, config) {
        println!(
            "[DEBUG] schedule_victory_transition: check_victory returned: {:?}",
            outcome
        );

        *pending_transition = Some(enter_end_game(outcome));
    } else {
        println!(
            "[DEBUG] schedule_victory_transition: check_victory returned None — no victory"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_app_state_is_main_menu() {
        assert_eq!(AppState::default(), AppState::MainMenu);
    }

    #[test]
    fn shared_overlay_none_is_not_open() {
        assert!(!SharedOverlayState::None.is_open());
    }

    #[test]
    fn shared_overlay_settings_is_open() {
        assert!(SharedOverlayState::Settings.is_open());
    }

    #[test]
    fn shared_overlay_role_settings_is_open() {
        assert!(SharedOverlayState::RoleSettings.is_open());
    }

    #[test]
    fn enter_body_reported_produces_correct_state() {
        let state = enter_body_reported(1, 2);

        match state {
            MatchState::BodyReported(body) => {
                assert_eq!(body.reporter_id, 1);
                assert_eq!(body.corpse_id, 2);
                assert!((body.timer_remaining - 3.0).abs() < f32::EPSILON);
            }
            _ => panic!("Expected BodyReported"),
        }
    }

    #[test]
    fn enter_meeting_produces_discussion_state() {
        let state = enter_meeting();

        match state {
            MatchState::Meeting(meeting) => {
                assert_eq!(meeting.phase, MeetingPhase::Discussion);
                assert!(meeting.selected_vote.is_none());
                assert!(meeting.vote_tally.is_none());
            }
            _ => panic!("Expected Meeting"),
        }
    }

    #[test]
    fn enter_playing_produces_playing_state() {
        assert!(matches!(enter_playing(), MatchState::Playing));
    }

    #[test]
    fn default_overlay_state_is_none() {
        assert_eq!(OverlayState::default(), OverlayState::None);
    }

    #[test]
    fn activity_overlay_is_not_none() {
        assert_ne!(OverlayState::Activity, OverlayState::None);
    }
}
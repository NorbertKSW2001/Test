use crate::network::dto::{MatchStateDto, VoiceContextDto};

pub const DEFAULT_PROXIMITY_RADIUS_TILES: f32 = 8.0;
pub const DEFAULT_PROXIMITY_FALLOFF_START_TILES: f32 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VoiceChatMode {
    Disabled,
    Proximity {
        radius_tiles: f32,
        falloff_start_tiles: f32,
    },
    Global,
}

impl VoiceChatMode {
    pub fn default_proximity() -> Self {
        Self::Proximity {
            radius_tiles: DEFAULT_PROXIMITY_RADIUS_TILES,
            falloff_start_tiles: DEFAULT_PROXIMITY_FALLOFF_START_TILES,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceGameContext {
    Lobby,
    MatchPlaying,
    BodyReported,
    MeetingDiscussion,
    MeetingResults,
    Verdict,
    EndGame,
}

impl VoiceGameContext {
    pub fn mode(self) -> VoiceChatMode {
        match self {
            Self::Lobby | Self::MatchPlaying => VoiceChatMode::default_proximity(),
            Self::BodyReported => VoiceChatMode::Disabled,
            Self::MeetingDiscussion | Self::MeetingResults | Self::Verdict | Self::EndGame => {
                VoiceChatMode::Global
            }
        }
    }

    pub fn from_match_state_dto(match_state: MatchStateDto) -> Self {
        match match_state {
            MatchStateDto::Playing => Self::MatchPlaying,
            MatchStateDto::BodyReported => Self::BodyReported,
            MatchStateDto::MeetingDiscussion => Self::MeetingDiscussion,
            MatchStateDto::MeetingResults => Self::MeetingResults,
            MatchStateDto::Verdict => Self::Verdict,
            MatchStateDto::EndGame => Self::EndGame,
        }
    }

    pub fn to_dto(self) -> VoiceContextDto {
        match self {
            Self::Lobby => VoiceContextDto::Lobby,
            Self::MatchPlaying => VoiceContextDto::MatchPlaying,
            Self::BodyReported => VoiceContextDto::BodyReported,
            Self::MeetingDiscussion => VoiceContextDto::MeetingDiscussion,
            Self::MeetingResults => VoiceContextDto::MeetingResults,
            Self::Verdict => VoiceContextDto::Verdict,
            Self::EndGame => VoiceContextDto::EndGame,
        }
    }

    pub fn from_dto(dto: VoiceContextDto) -> Self {
        match dto {
            VoiceContextDto::Lobby => Self::Lobby,
            VoiceContextDto::MatchPlaying => Self::MatchPlaying,
            VoiceContextDto::BodyReported => Self::BodyReported,
            VoiceContextDto::MeetingDiscussion => Self::MeetingDiscussion,
            VoiceContextDto::MeetingResults => Self::MeetingResults,
            VoiceContextDto::Verdict => Self::Verdict,
            VoiceContextDto::EndGame => Self::EndGame,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VoiceRoutingPolicy {
    pub mode: VoiceChatMode,
    pub ghosts_hear_living: bool,
    pub living_hear_ghosts: bool,
}

impl VoiceRoutingPolicy {
    pub fn for_context(context: VoiceGameContext) -> Self {
        match context {
            VoiceGameContext::BodyReported => Self::disabled(),
            VoiceGameContext::EndGame => Self {
                mode: VoiceChatMode::Global,
                ghosts_hear_living: true,
                living_hear_ghosts: true,
            },
            VoiceGameContext::Lobby
            | VoiceGameContext::MatchPlaying
            | VoiceGameContext::MeetingDiscussion
            | VoiceGameContext::MeetingResults
            | VoiceGameContext::Verdict => Self {
                mode: context.mode(),
                ghosts_hear_living: true,
                living_hear_ghosts: false,
            },
        }
    }

    pub fn disabled() -> Self {
        Self {
            mode: VoiceChatMode::Disabled,
            ghosts_hear_living: false,
            living_hear_ghosts: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_reported_defaults_to_disabled_voice() {
        assert_eq!(VoiceGameContext::BodyReported.mode(), VoiceChatMode::Disabled);
        assert_eq!(
            VoiceRoutingPolicy::for_context(VoiceGameContext::BodyReported),
            VoiceRoutingPolicy::disabled()
        );
    }

    #[test]
    fn lobby_and_playing_default_to_proximity_voice() {
        assert_eq!(VoiceGameContext::Lobby.mode(), VoiceChatMode::default_proximity());
        assert_eq!(
            VoiceGameContext::MatchPlaying.mode(),
            VoiceChatMode::default_proximity()
        );
    }

    #[test]
    fn meeting_results_verdict_and_endgame_default_to_global_voice() {
        assert_eq!(VoiceGameContext::MeetingDiscussion.mode(), VoiceChatMode::Global);
        assert_eq!(VoiceGameContext::MeetingResults.mode(), VoiceChatMode::Global);
        assert_eq!(VoiceGameContext::Verdict.mode(), VoiceChatMode::Global);
        assert_eq!(VoiceGameContext::EndGame.mode(), VoiceChatMode::Global);
    }

    #[test]
    fn context_policy_uses_text_chat_like_ghost_rules_until_endgame() {
        for context in [
            VoiceGameContext::Lobby,
            VoiceGameContext::MatchPlaying,
            VoiceGameContext::MeetingDiscussion,
            VoiceGameContext::MeetingResults,
            VoiceGameContext::Verdict,
        ] {
            let policy = VoiceRoutingPolicy::for_context(context);
            assert!(policy.ghosts_hear_living);
            assert!(!policy.living_hear_ghosts);
        }
    }

    #[test]
    fn endgame_policy_ignores_life_state() {
        let policy = VoiceRoutingPolicy::for_context(VoiceGameContext::EndGame);
        assert_eq!(policy.mode, VoiceChatMode::Global);
        assert!(policy.ghosts_hear_living);
        assert!(policy.living_hear_ghosts);
    }

    #[test]
    fn voice_context_round_trips_through_dto() {
        for context in [
            VoiceGameContext::Lobby,
            VoiceGameContext::MatchPlaying,
            VoiceGameContext::BodyReported,
            VoiceGameContext::MeetingDiscussion,
            VoiceGameContext::MeetingResults,
            VoiceGameContext::Verdict,
            VoiceGameContext::EndGame,
        ] {
            assert_eq!(VoiceGameContext::from_dto(context.to_dto()), context);
        }
    }

    #[test]
    fn match_state_dto_maps_to_voice_context() {
        assert_eq!(
            VoiceGameContext::from_match_state_dto(MatchStateDto::Playing),
            VoiceGameContext::MatchPlaying
        );
        assert_eq!(
            VoiceGameContext::from_match_state_dto(MatchStateDto::BodyReported),
            VoiceGameContext::BodyReported
        );
        assert_eq!(
            VoiceGameContext::from_match_state_dto(MatchStateDto::MeetingDiscussion),
            VoiceGameContext::MeetingDiscussion
        );
        assert_eq!(
            VoiceGameContext::from_match_state_dto(MatchStateDto::MeetingResults),
            VoiceGameContext::MeetingResults
        );
        assert_eq!(
            VoiceGameContext::from_match_state_dto(MatchStateDto::Verdict),
            VoiceGameContext::Verdict
        );
        assert_eq!(
            VoiceGameContext::from_match_state_dto(MatchStateDto::EndGame),
            VoiceGameContext::EndGame
        );
    }
}
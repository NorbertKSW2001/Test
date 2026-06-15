use serde::{Deserialize, Serialize};

use crate::network::ids::{
    NetworkEntityId,
    NetworkMessageSequence,
    NetworkPlayerId,
    NetworkTick,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomCode(String);

impl RoomCode {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NetworkAuthorityMode {
    Offline,
    Host,
    Client,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RoleKindDto {
    Robot,
    Virus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LifeStateDto {
    Alive,
    Dead,
    Ghost,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MatchStateDto {
    Playing,
    BodyReported,
    MeetingDiscussion,
    MeetingResults,
    Verdict,
    EndGame,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MeetingPhaseDto {
    Discussion,
    Results,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActivityKindDto {
    TaskListTask,
    RoleAction,
    WorldAction,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityLaunchMessage {
    pub kind: ActivityKindDto,
    pub object_id: String,
    pub activity_type: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityCompletionMessage {
    pub sequence: NetworkMessageSequence,
    pub kind: ActivityKindDto,
    pub object_id: String,
    pub activity_type: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskSnapshotDto {
    pub object_id: String,
    pub task_type: String,
    pub is_completed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VoteTargetDto {
    Skip,
    Player {
        target_network_player_id: NetworkPlayerId,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoteSelectionMessage {
    pub sequence: NetworkMessageSequence,
    pub target: Option<VoteTargetDto>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerVoteCountDto {
    pub target_network_player_id: NetworkPlayerId,
    pub votes: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoteTallySnapshotDto {
    pub skip_votes: u32,
    pub player_votes: Vec<PlayerVoteCountDto>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MeetingOutcomeDto {
    NoElimination,
    Eliminated {
        target_network_player_id: Option<NetworkPlayerId>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerdictSnapshotDto {
    pub timer_remaining: f32,
    pub outcome: MeetingOutcomeDto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VictoryReasonDto {
    AllThreatsEliminated,
    TasksCompleted,
    ThreatParity,
    RoleObjective,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VictoryOutcomeDto {
    Robots {
        reason: VictoryReasonDto,
    },
    Threats {
        reason: VictoryReasonDto,
    },
    Neutral {
        winner_network_entity_id: Option<NetworkEntityId>,
        reason: VictoryReasonDto,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BodyReportedSnapshotDto {
    pub reporter_network_entity_id: Option<NetworkEntityId>,
    pub corpse_network_entity_id: Option<NetworkEntityId>,
    pub timer_remaining: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeetingSnapshotDto {
    pub phase: MeetingPhaseDto,
    pub timer_remaining: f32,
    pub submitted_vote_count: usize,
    pub vote_tally: Option<VoteTallySnapshotDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EndGameSnapshotDto {
    pub outcome: VictoryOutcomeDto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReturnToLobbyReasonDto {
    MatchEnded,
    HostReturned,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReturnToLobbyMessage {
    pub lifecycle_sequence: NetworkMessageSequence,
    pub reason: ReturnToLobbyReasonDto,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifecycleAckMessage {
    pub sequence: NetworkMessageSequence,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HeartbeatMessage {
    pub sequence: NetworkMessageSequence,
    pub sender_time_seconds: f32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostRolePoolDto {
    pub enabled_roles: Vec<RoleKindDto>,
    pub threat_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicRoleDataDto {
    pub revealed_role: Option<RoleKindDto>,
}

impl PublicRoleDataDto {
    pub fn hidden() -> Self {
        Self {
            revealed_role: None,
        }
    }

    pub fn revealed(role_kind: RoleKindDto) -> Self {
        Self {
            revealed_role: Some(role_kind),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LobbyPlayerSnapshotDto {
    pub network_player_id: NetworkPlayerId,
    pub network_entity_id: NetworkEntityId,
    pub name: String,
    pub x: f32,
    pub y: f32,
    pub is_ready: bool,
    pub is_host: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LobbySnapshotMessage {
    pub tick: NetworkTick,
    pub players: Vec<LobbyPlayerSnapshotDto>,
    pub host_role_pool: HostRolePoolDto,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlayerSnapshotDto {
    pub network_entity_id: NetworkEntityId,
    pub network_player_id: NetworkPlayerId,
    pub name: String,
    pub x: f32,
    pub y: f32,
    pub life_state: LifeStateDto,
    pub public_role_data: PublicRoleDataDto,
    pub active_tasks: Vec<TaskSnapshotDto>,
    pub task_lists_completed: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CorpseSnapshotDto {
    pub network_entity_id: NetworkEntityId,
    pub owner_player_entity_id: NetworkEntityId,
    pub x: f32,
    pub y: f32,
    pub reported: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MatchSnapshotMessage {
    pub tick: NetworkTick,
    pub match_state: MatchStateDto,
    pub players: Vec<PlayerSnapshotDto>,
    pub corpses: Vec<CorpseSnapshotDto>,
    pub body_reported: Option<BodyReportedSnapshotDto>,
    pub meeting: Option<MeetingSnapshotDto>,
    pub verdict: Option<VerdictSnapshotDto>,
    pub end_game: Option<EndGameSnapshotDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StartMatchMessage {
    pub lifecycle_sequence: NetworkMessageSequence,
    pub tick: NetworkTick,
    pub match_map_id: String,
    pub local_player_id: NetworkPlayerId,
    pub initial_snapshot: MatchSnapshotMessage,
    pub private_role: RoleKindDto,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinRequestMessage {
    pub requested_name: String,
    pub client_protocol_version: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinAcceptedMessage {
    pub assigned_player_id: NetworkPlayerId,
    pub room_code: Option<RoomCode>,
    pub server_protocol_version: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinRejectedMessage {
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InputStateMessage {
    pub sequence: NetworkMessageSequence,
    pub dt_hint: f32,
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadyToggleMessage {
    pub sequence: NetworkMessageSequence,
    pub is_ready: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum InteractionChannelDto {
    Utility,
    Report,
    Faction,
    Role,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InteractionAttemptMessage {
    pub sequence: NetworkMessageSequence,
    pub channel: InteractionChannelDto,
    pub target_network_entity_id: Option<NetworkEntityId>,
    pub interactable_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeetingTextChatMessage {
    pub sequence: NetworkMessageSequence,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextChatBroadcastMessage {
    pub sequence: NetworkMessageSequence,
    pub sender_player_id: NetworkPlayerId,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VoiceContextDto {
    Lobby,
    MatchPlaying,
    BodyReported,
    MeetingDiscussion,
    MeetingResults,
    Verdict,
    EndGame,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct VoicePacketRouteMetadataDto {
    pub route_gain: f32,
    pub context: VoiceContextDto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VoicePayloadFormatDto {
    PcmF32Le,
    PcmI16Le,
    Opus,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoicePacketMessage {
    pub sequence: NetworkMessageSequence,
    pub voice_frame_sequence: u32,
    pub speaker_player_id: NetworkPlayerId,
    pub route_metadata: Option<VoicePacketRouteMetadataDto>,
    pub payload_format: VoicePayloadFormatDto,
    pub sample_rate_hz: u32,
    pub frame_ms: u32,
    pub payload: Vec<u8>,
}
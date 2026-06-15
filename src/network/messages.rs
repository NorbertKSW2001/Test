use serde::{Deserialize, Serialize};

use crate::network::dto::{
    ActivityCompletionMessage,
    ActivityLaunchMessage,
    HeartbeatMessage,
    InputStateMessage,
    InteractionAttemptMessage,
    JoinAcceptedMessage,
    JoinRejectedMessage,
    JoinRequestMessage,
    LifecycleAckMessage,
    LobbySnapshotMessage,
    MatchSnapshotMessage,
    MeetingTextChatMessage,
    ReadyToggleMessage,
    ReturnToLobbyMessage,
    StartMatchMessage,
    TextChatBroadcastMessage,
    VoicePacketMessage,
    VoteSelectionMessage,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ClientToHostMessage {
    JoinRequest(JoinRequestMessage),
    InputState(InputStateMessage),
    ReadyToggle(ReadyToggleMessage),
    InteractionAttempt(InteractionAttemptMessage),
    ActivityCompletion(ActivityCompletionMessage),
    VoteSelection(VoteSelectionMessage),
    LifecycleAck(LifecycleAckMessage),
    Heartbeat(HeartbeatMessage),
    MeetingTextChat(MeetingTextChatMessage),
    VoicePacket(VoicePacketMessage),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum HostToClientMessage {
    JoinAccepted(JoinAcceptedMessage),
    JoinRejected(JoinRejectedMessage),
    LobbySnapshot(LobbySnapshotMessage),
    StartMatch(StartMatchMessage),
    MatchSnapshot(MatchSnapshotMessage),
    ActivityLaunch(ActivityLaunchMessage),
    ReturnToLobby(ReturnToLobbyMessage),
    Heartbeat(HeartbeatMessage),
    TextChatBroadcast(TextChatBroadcastMessage),
    VoicePacket(VoicePacketMessage),
}
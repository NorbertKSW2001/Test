use crate::network::ids::{NetworkMessageSequence, NetworkPlayerId};
use crate::network::messages::HostToClientMessage;

pub const RELIABLE_RETRY_INTERVAL_SECONDS: f32 = 0.25;
pub const RELIABLE_MAX_ATTEMPTS: u32 = 40;

pub const HEARTBEAT_INTERVAL_SECONDS: f32 = 1.0;
pub const CONNECTION_WARN_AFTER_SECONDS: f32 = 5.0;
pub const CONNECTION_TIMEOUT_AFTER_SECONDS: f32 = 15.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReliableLifecycleKind {
    StartMatch,
    ReturnToLobby,
    MeetingTextChat,
}

#[derive(Debug, Clone)]
pub struct PendingReliableLifecycleEvent {
    pub recipient: NetworkPlayerId,
    pub sequence: NetworkMessageSequence,
    pub kind: ReliableLifecycleKind,
    pub message: HostToClientMessage,
    pub first_sent_seconds: f32,
    pub last_sent_seconds: f32,
    pub attempts: u32,
}

#[derive(Debug, Clone)]
pub struct ReliableHostLifecycleTracker {
    next_sequence_value: u32,
    pending: Vec<PendingReliableLifecycleEvent>,
}

impl ReliableHostLifecycleTracker {
    pub fn new() -> Self {
        Self {
            next_sequence_value: 1,
            pending: Vec::new(),
        }
    }

    pub fn reset(&mut self) {
        self.next_sequence_value = 1;
        self.pending.clear();
    }

    pub fn clear_pending(&mut self) {
        self.pending.clear();
    }

    pub fn next_sequence(&mut self) -> NetworkMessageSequence {
        let sequence = NetworkMessageSequence::new(self.next_sequence_value);
        self.next_sequence_value = self.next_sequence_value.wrapping_add(1).max(1);
        sequence
    }

    pub fn queue_sent_event(
        &mut self,
        recipient: NetworkPlayerId,
        sequence: NetworkMessageSequence,
        kind: ReliableLifecycleKind,
        message: HostToClientMessage,
        now_seconds: f32,
    ) {
        self.pending.retain(|event| {
            !(event.recipient == recipient
                && event.sequence == sequence
                && event.kind == kind)
        });

        self.pending.push(PendingReliableLifecycleEvent {
            recipient,
            sequence,
            kind,
            message,
            first_sent_seconds: now_seconds,
            last_sent_seconds: now_seconds,
            attempts: 1,
        });
    }

    pub fn acknowledge(
        &mut self,
        recipient: NetworkPlayerId,
        sequence: NetworkMessageSequence,
    ) -> bool {
        let before = self.pending.len();

        self.pending
            .retain(|event| !(event.recipient == recipient && event.sequence == sequence));

        before != self.pending.len()
    }

    pub fn due_retries(
        &mut self,
        now_seconds: f32,
    ) -> Vec<(NetworkPlayerId, HostToClientMessage)> {
        let mut due = Vec::new();

        for event in &mut self.pending {
            if event.attempts >= RELIABLE_MAX_ATTEMPTS {
                continue;
            }

            if now_seconds - event.last_sent_seconds >= RELIABLE_RETRY_INTERVAL_SECONDS {
                event.last_sent_seconds = now_seconds;
                event.attempts += 1;
                due.push((event.recipient, event.message.clone()));
            }
        }

        self.pending
            .retain(|event| event.attempts < RELIABLE_MAX_ATTEMPTS);

        due
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }
}

#[derive(Debug, Clone)]
pub struct AppliedLifecycleRecord {
    pub sequence: NetworkMessageSequence,
    pub kind: ReliableLifecycleKind,
}

#[derive(Debug, Clone)]
pub struct ReliableClientLifecycleTracker {
    applied: Vec<AppliedLifecycleRecord>,
}

impl ReliableClientLifecycleTracker {
    pub fn new() -> Self {
        Self {
            applied: Vec::new(),
        }
    }

    pub fn reset(&mut self) {
        self.applied.clear();
    }

    pub fn has_applied(
        &self,
        sequence: NetworkMessageSequence,
        kind: ReliableLifecycleKind,
    ) -> bool {
        self.applied
            .iter()
            .any(|record| record.sequence == sequence && record.kind == kind)
    }

    pub fn mark_applied(
        &mut self,
        sequence: NetworkMessageSequence,
        kind: ReliableLifecycleKind,
    ) -> bool {
        if self.has_applied(sequence, kind) {
            return false;
        }

        self.applied.push(AppliedLifecycleRecord { sequence, kind });

        if self.applied.len() > 64 {
            let excess = self.applied.len() - 64;
            self.applied.drain(0..excess);
        }

        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientMessageKind {
    InputState,
    ReadyToggle,
    InteractionAttempt,
    ActivityCompletion,
    VoteSelection,
    MeetingTextChat,
    Heartbeat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ProcessedClientSequenceRecord {
    player_id: NetworkPlayerId,
    kind: ClientMessageKind,
    sequence: NetworkMessageSequence,
}

#[derive(Debug, Clone)]
pub struct ClientSequenceDedupe {
    processed: Vec<ProcessedClientSequenceRecord>,
}

impl ClientSequenceDedupe {
    pub fn new() -> Self {
        Self {
            processed: Vec::new(),
        }
    }

    pub fn reset(&mut self) {
        self.processed.clear();
    }

    pub fn accept(
        &mut self,
        player_id: NetworkPlayerId,
        kind: ClientMessageKind,
        sequence: NetworkMessageSequence,
    ) -> bool {
        let duplicate = self.processed.iter().any(|record| {
            record.player_id == player_id
                && record.kind == kind
                && record.sequence == sequence
        });

        if duplicate {
            return false;
        }

        self.processed.push(ProcessedClientSequenceRecord {
            player_id,
            kind,
            sequence,
        });

        if self.processed.len() > 1024 {
            let excess = self.processed.len() - 1024;
            self.processed.drain(0..excess);
        }

        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionHealth {
    Healthy,
    Warning,
    TimedOut,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeartbeatPeerState {
    pub player_id: NetworkPlayerId,
    pub last_heard_seconds: f32,
}

#[derive(Debug, Clone)]
pub struct HeartbeatTracker {
    last_sent_seconds: f32,
    host_last_heard_seconds: Option<f32>,
    clients: Vec<HeartbeatPeerState>,
}

impl HeartbeatTracker {
    pub fn new() -> Self {
        Self {
            last_sent_seconds: -HEARTBEAT_INTERVAL_SECONDS,
            host_last_heard_seconds: None,
            clients: Vec::new(),
        }
    }

    pub fn reset(&mut self) {
        self.last_sent_seconds = -HEARTBEAT_INTERVAL_SECONDS;
        self.host_last_heard_seconds = None;
        self.clients.clear();
    }

    pub fn should_send(&mut self, now_seconds: f32) -> bool {
        if now_seconds - self.last_sent_seconds >= HEARTBEAT_INTERVAL_SECONDS {
            self.last_sent_seconds = now_seconds;
            return true;
        }

        false
    }

    pub fn record_host_heard(&mut self, now_seconds: f32) {
        self.host_last_heard_seconds = Some(now_seconds);
    }

    pub fn record_client_heard(
        &mut self,
        player_id: NetworkPlayerId,
        now_seconds: f32,
    ) {
        if let Some(existing) = self
            .clients
            .iter_mut()
            .find(|client| client.player_id == player_id)
        {
            existing.last_heard_seconds = now_seconds;
            return;
        }

        self.clients.push(HeartbeatPeerState {
            player_id,
            last_heard_seconds: now_seconds,
        });
    }

    pub fn host_health(&self, now_seconds: f32) -> ConnectionHealth {
        let Some(last_heard) = self.host_last_heard_seconds else {
            return ConnectionHealth::Healthy;
        };

        elapsed_to_health(now_seconds - last_heard)
    }

    pub fn client_health(
        &self,
        player_id: NetworkPlayerId,
        now_seconds: f32,
    ) -> Option<ConnectionHealth> {
        let state = self
            .clients
            .iter()
            .find(|client| client.player_id == player_id)?;

        Some(elapsed_to_health(now_seconds - state.last_heard_seconds))
    }

    pub fn clients(&self) -> &[HeartbeatPeerState] {
        &self.clients
    }
}

fn elapsed_to_health(elapsed_seconds: f32) -> ConnectionHealth {
    if elapsed_seconds >= CONNECTION_TIMEOUT_AFTER_SECONDS {
        ConnectionHealth::TimedOut
    } else if elapsed_seconds >= CONNECTION_WARN_AFTER_SECONDS {
        ConnectionHealth::Warning
    } else {
        ConnectionHealth::Healthy
    }
}
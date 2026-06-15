use crate::entities::corpse::Corpse;
use crate::entities::id::EntityId;
use crate::entities::life_state::LifeState;
use crate::entities::meeting_outcome::MeetingOutcome;
use crate::entities::player::Player;
use crate::entities::role::{Role, RoleKind};
use crate::entities::vote_tally::VoteTally;
use crate::network::dto::{
    CorpseSnapshotDto,
    EndGameSnapshotDto,
    LifeStateDto,
    LobbyPlayerSnapshotDto,
    LobbySnapshotMessage,
    MatchSnapshotMessage,
    MatchStateDto,
    MeetingOutcomeDto,
    MeetingPhaseDto,
    MeetingSnapshotDto,
    PlayerSnapshotDto,
    RoleKindDto,
    TaskSnapshotDto,
    VerdictSnapshotDto,
    VictoryOutcomeDto,
    VictoryReasonDto,
    VoteTallySnapshotDto,
};
use crate::network::entity_map::{NetworkEntityMap, NetworkEntityMapError};
use crate::network::ids::{NetworkEntityId, NetworkPlayerId};
use crate::screens::in_match::MatchSession;
use crate::screens::lobby::{LobbyPlayerState, LobbySession};
use crate::systems::app_state::{
    BodyReportedState,
    EndGameState,
    MatchState,
    MeetingPhase,
    MeetingState,
    VerdictState,
};
use crate::systems::victory::{VictoryOutcome, VictoryReason};
use crate::tasks::manager::Task;

#[derive(Debug)]
pub enum ApplySnapshotError {
    EntityMap(NetworkEntityMapError),
    MissingCorpseOwner {
        owner_network_entity_id: NetworkEntityId,
    },
}

impl From<NetworkEntityMapError> for ApplySnapshotError {
    fn from(value: NetworkEntityMapError) -> Self {
        Self::EntityMap(value)
    }
}

pub fn apply_lobby_snapshot(
    session: &mut LobbySession,
    snapshot: &LobbySnapshotMessage,
) -> Result<(), ApplySnapshotError> {
    for player_snapshot in &snapshot.players {
        apply_lobby_player_snapshot(session, player_snapshot)?;
    }

    remove_lobby_players_absent_from_snapshot(session, snapshot);

    Ok(())
}

pub fn apply_match_snapshot(
    session: &mut MatchSession,
    snapshot: &MatchSnapshotMessage,
) -> Result<(), ApplySnapshotError> {
    for player_snapshot in &snapshot.players {
        apply_match_player_snapshot(session, player_snapshot)?;
    }

    remove_match_players_absent_from_snapshot(session, snapshot);

    for corpse_snapshot in &snapshot.corpses {
        apply_corpse_snapshot(session, corpse_snapshot)?;
    }

    remove_corpses_absent_from_snapshot(session, snapshot);

    apply_replicated_match_state(session, snapshot);

    Ok(())
}

fn apply_lobby_player_snapshot(
    session: &mut LobbySession,
    snapshot: &LobbyPlayerSnapshotDto,
) -> Result<EntityId, ApplySnapshotError> {
    let local_entity_id = get_or_create_lobby_player_entity(session, snapshot)?;

    if let Some(player) = session.entity_manager.get_player_mut(local_entity_id) {
        player.name = snapshot.name.clone();
        player.actor.x = snapshot.x;
        player.actor.y = snapshot.y;
        player.life_state = LifeState::Alive;
    }

    if let Some(lobby_player) = session
        .players
        .iter_mut()
        .find(|player| player.network_player_id == snapshot.network_player_id)
    {
        lobby_player.entity_id = local_entity_id;
        lobby_player.network_entity_id = snapshot.network_entity_id;
        lobby_player.name = snapshot.name.clone();
        lobby_player.is_ready = snapshot.is_ready;
    } else {
        let is_local = session.local_player_id == local_entity_id;

        session.players.push(LobbyPlayerState {
            entity_id: local_entity_id,
            network_player_id: snapshot.network_player_id,
            network_entity_id: snapshot.network_entity_id,
            name: snapshot.name.clone(),
            is_local,
            is_static_test_player: false,
            is_ready: snapshot.is_ready,
        });
    }

    Ok(local_entity_id)
}

fn get_or_create_lobby_player_entity(
    session: &mut LobbySession,
    snapshot: &LobbyPlayerSnapshotDto,
) -> Result<EntityId, ApplySnapshotError> {
    if let Some(local_entity_id) = session
        .network_entity_map
        .local_entity_for_network_entity(snapshot.network_entity_id)
    {
        return Ok(local_entity_id);
    }

    let local_entity_id = session.entity_manager.id_generator.generate();

    let player = Player::with_name(
        local_entity_id,
        snapshot.x,
        snapshot.y,
        Role::robot(),
        snapshot.name.clone(),
    );

    session.entity_manager.add_player(player);

    session.network_entity_map.register_player_entity(
        snapshot.network_player_id,
        snapshot.network_entity_id,
        local_entity_id,
    )?;

    Ok(local_entity_id)
}

fn remove_lobby_players_absent_from_snapshot(
    session: &mut LobbySession,
    snapshot: &LobbySnapshotMessage,
) {
    let local_player_id = session.local_player_id;

    let snapshot_network_players: Vec<NetworkPlayerId> = snapshot
        .players
        .iter()
        .map(|player| player.network_player_id)
        .collect();

    let players_to_remove: Vec<EntityId> = session
        .players
        .iter()
        .filter(|player| player.entity_id != local_player_id)
        .filter(|player| !snapshot_network_players.contains(&player.network_player_id))
        .map(|player| player.entity_id)
        .collect();

    for entity_id in players_to_remove {
        session.entity_manager.remove_player(entity_id);
        session
            .network_entity_map
            .unregister_entity_by_local_id(entity_id);
    }

    session.players.retain(|player| {
        player.entity_id == local_player_id
            || snapshot_network_players.contains(&player.network_player_id)
    });
}

fn apply_match_player_snapshot(
    session: &mut MatchSession,
    snapshot: &PlayerSnapshotDto,
) -> Result<EntityId, ApplySnapshotError> {
    let local_entity_id = get_or_create_match_player_entity(session, snapshot)?;

    if let Some(player) = session.entity_manager.get_player_mut(local_entity_id) {
        player.name = snapshot.name.clone();
        player.actor.x = snapshot.x;
        player.actor.y = snapshot.y;
        player.life_state = life_state_from_dto(snapshot.life_state);

        let tasks = tasks_from_snapshot(&snapshot.active_tasks);
        player
            .task_manager
            .replace_task_list(tasks, snapshot.task_lists_completed);
    }

    Ok(local_entity_id)
}

fn get_or_create_match_player_entity(
    session: &mut MatchSession,
    snapshot: &PlayerSnapshotDto,
) -> Result<EntityId, ApplySnapshotError> {
    if let Some(local_entity_id) = session
        .network_entity_map
        .local_entity_for_network_entity(snapshot.network_entity_id)
    {
        return Ok(local_entity_id);
    }

    let local_entity_id = session.entity_manager.id_generator.generate();

    let role = snapshot
        .public_role_data
        .revealed_role
        .map(role_kind_from_dto)
        .map(Role::from_kind)
        .unwrap_or_else(Role::robot);

    let mut player = Player::with_name(
        local_entity_id,
        snapshot.x,
        snapshot.y,
        role,
        snapshot.name.clone(),
    );

    player.task_manager.replace_task_list(
        tasks_from_snapshot(&snapshot.active_tasks),
        snapshot.task_lists_completed,
    );

    session.entity_manager.add_player(player);

    session.network_entity_map.register_player_entity(
        snapshot.network_player_id,
        snapshot.network_entity_id,
        local_entity_id,
    )?;

    Ok(local_entity_id)
}

fn tasks_from_snapshot(tasks: &[TaskSnapshotDto]) -> Vec<Task> {
    tasks
        .iter()
        .map(|task| Task {
            object_id: task.object_id.clone(),
            task_type: task.task_type.clone(),
            is_completed: task.is_completed,
        })
        .collect()
}

fn remove_match_players_absent_from_snapshot(
    session: &mut MatchSession,
    snapshot: &MatchSnapshotMessage,
) {
    let local_player_id = session.local_player_id;

    let snapshot_network_entities: Vec<NetworkEntityId> = snapshot
        .players
        .iter()
        .map(|player| player.network_entity_id)
        .collect();

    let players_to_remove: Vec<EntityId> = session
        .entity_manager
        .players()
        .filter(|player| player.actor.entity_id != local_player_id)
        .filter(|player| {
            let Some(network_entity_id) = session
                .network_entity_map
                .network_entity_for_local_entity(player.actor.entity_id)
            else {
                return false;
            };

            !snapshot_network_entities.contains(&network_entity_id)
        })
        .map(|player| player.actor.entity_id)
        .collect();

    for entity_id in players_to_remove {
        session.entity_manager.remove_player(entity_id);
        session
            .network_entity_map
            .unregister_entity_by_local_id(entity_id);
    }
}

fn apply_corpse_snapshot(
    session: &mut MatchSession,
    snapshot: &CorpseSnapshotDto,
) -> Result<EntityId, ApplySnapshotError> {
    let owner_local_entity_id = session
        .network_entity_map
        .local_entity_for_network_entity(snapshot.owner_player_entity_id)
        .ok_or(ApplySnapshotError::MissingCorpseOwner {
            owner_network_entity_id: snapshot.owner_player_entity_id,
        })?;

    let local_corpse_entity_id = get_or_create_corpse_entity(
        &mut session.network_entity_map,
        &mut session.entity_manager,
        snapshot,
        owner_local_entity_id,
    )?;

    if let Some(corpse) = session.entity_manager.get_corpse_mut(local_corpse_entity_id) {
        corpse.actor.x = snapshot.x;
        corpse.actor.y = snapshot.y;
        corpse.reported = snapshot.reported;
    }

    Ok(local_corpse_entity_id)
}

fn get_or_create_corpse_entity(
    network_entity_map: &mut NetworkEntityMap,
    entity_manager: &mut crate::entities::entity_manager::EntityManager,
    snapshot: &CorpseSnapshotDto,
    owner_local_entity_id: EntityId,
) -> Result<EntityId, ApplySnapshotError> {
    if let Some(local_entity_id) =
        network_entity_map.local_entity_for_network_entity(snapshot.network_entity_id)
    {
        return Ok(local_entity_id);
    }

    let local_corpse_entity_id = entity_manager.id_generator.generate();

    let corpse = Corpse::new(
        local_corpse_entity_id,
        owner_local_entity_id,
        snapshot.x,
        snapshot.y,
    );

    entity_manager.add_corpse(corpse);

    network_entity_map.register_entity(
        snapshot.network_entity_id,
        local_corpse_entity_id,
    )?;

    Ok(local_corpse_entity_id)
}

fn remove_corpses_absent_from_snapshot(
    session: &mut MatchSession,
    snapshot: &MatchSnapshotMessage,
) {
    let snapshot_network_corpses: Vec<NetworkEntityId> = snapshot
        .corpses
        .iter()
        .map(|corpse| corpse.network_entity_id)
        .collect();

    let corpses_to_remove: Vec<EntityId> = session
        .entity_manager
        .corpses()
        .filter(|corpse| {
            let Some(network_entity_id) = session
                .network_entity_map
                .network_entity_for_local_entity(corpse.actor.entity_id)
            else {
                return false;
            };

            !snapshot_network_corpses.contains(&network_entity_id)
        })
        .map(|corpse| corpse.actor.entity_id)
        .collect();

    for entity_id in corpses_to_remove {
        session.entity_manager.remove_corpse(entity_id);
        session
            .network_entity_map
            .unregister_entity_by_local_id(entity_id);
    }
}

fn apply_replicated_match_state(
    session: &mut MatchSession,
    snapshot: &MatchSnapshotMessage,
) {
    match snapshot.match_state {
        MatchStateDto::Playing => {
            if !matches!(session.match_state, MatchState::Playing) {
                session.match_state = MatchState::Playing;
                session.pending_transition = None;
                session.active_activity = None;
                session.network_meeting_votes.clear();
            }
        }

        MatchStateDto::BodyReported => {
            let Some(body_reported) = &snapshot.body_reported else {
                return;
            };

            let reporter_id = body_reported
                .reporter_network_entity_id
                .and_then(|network_entity_id| {
                    session
                        .network_entity_map
                        .local_entity_for_network_entity(network_entity_id)
                })
                .unwrap_or(session.local_player_id);

            let corpse_id = body_reported
                .corpse_network_entity_id
                .and_then(|network_entity_id| {
                    session
                        .network_entity_map
                        .local_entity_for_network_entity(network_entity_id)
                })
                .or_else(|| {
                    session
                        .entity_manager
                        .corpses()
                        .next()
                        .map(|corpse| corpse.actor.entity_id)
                })
                .unwrap_or(0);

            session.match_state = MatchState::BodyReported(BodyReportedState {
                reporter_id,
                corpse_id,
                timer_remaining: body_reported.timer_remaining,
            });
            session.pending_transition = None;
            session.active_activity = None;
            session.network_meeting_votes.clear();
        }

        MatchStateDto::MeetingDiscussion | MatchStateDto::MeetingResults => {
            let Some(meeting) = &snapshot.meeting else {
                return;
            };

            apply_meeting_snapshot(session, meeting);
        }

        MatchStateDto::Verdict => {
            let Some(verdict) = &snapshot.verdict else {
                return;
            };

            apply_verdict_snapshot(session, verdict);
        }

        MatchStateDto::EndGame => {
            let Some(end_game) = &snapshot.end_game else {
                return;
            };

            apply_end_game_snapshot(session, end_game);
        }
    }
}

fn apply_meeting_snapshot(
    session: &mut MatchSession,
    snapshot: &MeetingSnapshotDto,
) {
    let phase = meeting_phase_from_dto(snapshot.phase);

    let selected_vote = if matches!(phase, MeetingPhase::Discussion) {
        match &session.match_state {
            MatchState::Meeting(existing)
                if matches!(existing.phase, MeetingPhase::Discussion) =>
            {
                existing.selected_vote
            }
            _ => None,
        }
    } else {
        None
    };

    session.match_state = MatchState::Meeting(MeetingState {
        timer_remaining: snapshot.timer_remaining,
        phase,
        selected_vote,
        vote_tally: snapshot
            .vote_tally
            .as_ref()
            .map(|tally| vote_tally_from_dto(tally, session)),
    });
    session.pending_transition = None;
    session.active_activity = None;
}

fn apply_verdict_snapshot(
    session: &mut MatchSession,
    snapshot: &VerdictSnapshotDto,
) {
    session.match_state = MatchState::Verdict(VerdictState {
        timer_remaining: snapshot.timer_remaining,
        outcome: meeting_outcome_from_dto(&snapshot.outcome, session),
    });
    session.pending_transition = None;
    session.active_activity = None;
    session.network_meeting_votes.clear();
}

fn apply_end_game_snapshot(
    session: &mut MatchSession,
    snapshot: &EndGameSnapshotDto,
) {
    session.match_state = MatchState::EndGame(EndGameState {
        outcome: victory_outcome_from_dto(&snapshot.outcome, session),
    });
    session.pending_transition = None;
    session.active_activity = None;
    session.network_meeting_votes.clear();
}

pub fn life_state_from_dto(life_state: LifeStateDto) -> LifeState {
    match life_state {
        LifeStateDto::Alive => LifeState::Alive,
        LifeStateDto::Dead => LifeState::Dead,
        LifeStateDto::Ghost => LifeState::Ghost,
    }
}

pub fn role_kind_from_dto(role_kind: RoleKindDto) -> RoleKind {
    match role_kind {
        RoleKindDto::Robot => RoleKind::Robot,
        RoleKindDto::Virus => RoleKind::Virus,
    }
}

fn meeting_phase_from_dto(phase: MeetingPhaseDto) -> MeetingPhase {
    match phase {
        MeetingPhaseDto::Discussion => MeetingPhase::Discussion,
        MeetingPhaseDto::Results => MeetingPhase::Results,
    }
}

fn vote_tally_from_dto(
    tally: &VoteTallySnapshotDto,
    session: &MatchSession,
) -> VoteTally {
    let mut local_tally = VoteTally::default();
    local_tally.skip_votes = tally.skip_votes;

    for player_vote in &tally.player_votes {
        if let Some(local_entity_id) = session
            .network_entity_map
            .local_entity_for_network_player(player_vote.target_network_player_id)
        {
            local_tally
                .player_votes
                .insert(local_entity_id, player_vote.votes);
        }
    }

    local_tally
}

fn meeting_outcome_from_dto(
    outcome: &MeetingOutcomeDto,
    session: &MatchSession,
) -> MeetingOutcome {
    match *outcome {
        MeetingOutcomeDto::NoElimination => MeetingOutcome::NoElimination,
        MeetingOutcomeDto::Eliminated {
            target_network_player_id,
        } => {
            let target_entity_id = target_network_player_id
                .and_then(|network_player_id| {
                    session
                        .network_entity_map
                        .local_entity_for_network_player(network_player_id)
                })
                .unwrap_or(session.local_player_id);

            MeetingOutcome::Eliminated(target_entity_id)
        }
    }
}

fn victory_reason_from_dto(reason: VictoryReasonDto) -> VictoryReason {
    match reason {
        VictoryReasonDto::AllThreatsEliminated => VictoryReason::AllThreatsEliminated,
        VictoryReasonDto::TasksCompleted => VictoryReason::TasksCompleted,
        VictoryReasonDto::ThreatParity => VictoryReason::ThreatParity,
        VictoryReasonDto::RoleObjective => VictoryReason::RoleObjective,
    }
}

fn victory_outcome_from_dto(
    outcome: &VictoryOutcomeDto,
    session: &MatchSession,
) -> VictoryOutcome {
    match *outcome {
        VictoryOutcomeDto::Robots { reason } => {
            VictoryOutcome::Robots(victory_reason_from_dto(reason))
        }

        VictoryOutcomeDto::Threats { reason } => {
            VictoryOutcome::Threats(victory_reason_from_dto(reason))
        }

        VictoryOutcomeDto::Neutral {
            winner_network_entity_id,
            reason,
        } => {
            let winner = winner_network_entity_id
                .and_then(|network_entity_id| {
                    session
                        .network_entity_map
                        .local_entity_for_network_entity(network_entity_id)
                })
                .unwrap_or(session.local_player_id);

            VictoryOutcome::Neutral {
                winner,
                reason: victory_reason_from_dto(reason),
            }
        }
    }
}
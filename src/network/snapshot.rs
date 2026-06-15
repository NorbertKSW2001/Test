use crate::entities::life_state::LifeState;
use crate::entities::meeting_outcome::MeetingOutcome;
use crate::entities::role::RoleKind;
use crate::network::dto::{
    BodyReportedSnapshotDto,
    CorpseSnapshotDto,
    EndGameSnapshotDto,
    HostRolePoolDto,
    LifeStateDto,
    LobbyPlayerSnapshotDto,
    LobbySnapshotMessage,
    MatchSnapshotMessage,
    MatchStateDto,
    MeetingOutcomeDto,
    MeetingPhaseDto,
    MeetingSnapshotDto,
    PlayerSnapshotDto,
    PlayerVoteCountDto,
    PublicRoleDataDto,
    RoleKindDto,
    TaskSnapshotDto,
    VerdictSnapshotDto,
    VictoryOutcomeDto,
    VictoryReasonDto,
    VoteTallySnapshotDto,
};
use crate::network::ids::{NetworkEntityId, NetworkTick};
use crate::screens::in_match::MatchSession;
use crate::screens::lobby::LobbySession;
use crate::systems::app_state::{MatchState, MeetingPhase};
use crate::systems::match_setup::HostRolePool;
use crate::systems::victory::{VictoryOutcome, VictoryReason};

pub fn build_lobby_snapshot(
    session: &LobbySession,
    host_role_pool: &HostRolePool,
    tick: NetworkTick,
) -> LobbySnapshotMessage {
    let players = session
        .players
        .iter()
        .filter_map(|lobby_player| {
            let player = session
                .entity_manager
                .get_player(lobby_player.entity_id)?;

            Some(LobbyPlayerSnapshotDto {
                network_player_id: lobby_player.network_player_id,
                network_entity_id: lobby_player.network_entity_id,
                name: lobby_player.name.clone(),
                x: player.actor.x,
                y: player.actor.y,
                is_ready: lobby_player.is_ready,
                is_host: lobby_player.network_player_id.value() == 1,
            })
        })
        .collect();

    LobbySnapshotMessage {
        tick,
        players,
        host_role_pool: host_role_pool_to_dto(host_role_pool),
    }
}

pub fn build_match_snapshot(
    session: &MatchSession,
    tick: NetworkTick,
) -> MatchSnapshotMessage {
    let players = session
        .entity_manager
        .players()
        .filter_map(|player| {
            let local_entity_id = player.actor.entity_id;

            let network_entity_id = session
                .network_entity_map
                .network_entity_for_local_entity(local_entity_id)?;

            let network_player_id = session
                .network_entity_map
                .network_player_for_local_entity(local_entity_id)?;

            let active_tasks = player
                .task_manager
                .active_tasks
                .iter()
                .map(|task| TaskSnapshotDto {
                    object_id: task.object_id.clone(),
                    task_type: task.task_type.clone(),
                    is_completed: task.is_completed,
                })
                .collect();

            Some(PlayerSnapshotDto {
                network_entity_id,
                network_player_id,
                name: player.name.clone(),
                x: player.actor.x,
                y: player.actor.y,
                life_state: life_state_to_dto(player.life_state),
                public_role_data: public_role_data_for_player(),
                active_tasks,
                task_lists_completed: player.task_manager.lists_completed,
            })
        })
        .collect();

    let corpses = session
        .entity_manager
        .corpses()
        .filter_map(|corpse| {
            let local_corpse_entity_id = corpse.actor.entity_id;

            let Some(network_entity_id) = session
                .network_entity_map
                .network_entity_for_local_entity(local_corpse_entity_id)
            else {
                println!(
                    "[SNAPSHOT] Skipping corpse EntityId({}) because it has no NetworkEntityId mapping",
                    local_corpse_entity_id
                );
                return None;
            };

            let Some(owner_player_entity_id) = session
                .network_entity_map
                .network_entity_for_local_entity(corpse.owner_player_id)
            else {
                println!(
                    "[SNAPSHOT] Skipping corpse EntityId({}) because owner EntityId({}) has no NetworkEntityId mapping",
                    local_corpse_entity_id,
                    corpse.owner_player_id
                );
                return None;
            };

            Some(CorpseSnapshotDto {
                network_entity_id,
                owner_player_entity_id,
                x: corpse.actor.x,
                y: corpse.actor.y,
                reported: corpse.reported,
            })
        })
        .collect();

    MatchSnapshotMessage {
        tick,
        match_state: match_state_to_dto(&session.match_state),
        players,
        corpses,
        body_reported: body_reported_snapshot_to_dto(session),
        meeting: meeting_snapshot_to_dto(session),
        verdict: verdict_snapshot_to_dto(session),
        end_game: end_game_snapshot_to_dto(session),
    }
}

pub fn host_role_pool_to_dto(host_role_pool: &HostRolePool) -> HostRolePoolDto {
    HostRolePoolDto {
        enabled_roles: host_role_pool
            .enabled_roles
            .iter()
            .copied()
            .map(role_kind_to_dto)
            .collect(),
        threat_count: host_role_pool.threat_count,
    }
}

pub fn role_kind_to_dto(role_kind: RoleKind) -> RoleKindDto {
    match role_kind {
        RoleKind::Robot => RoleKindDto::Robot,
        RoleKind::Virus => RoleKindDto::Virus,
    }
}

pub fn life_state_to_dto(life_state: LifeState) -> LifeStateDto {
    match life_state {
        LifeState::Alive => LifeStateDto::Alive,
        LifeState::Dead => LifeStateDto::Dead,
        LifeState::Ghost => LifeStateDto::Ghost,
    }
}

pub fn match_state_to_dto(match_state: &MatchState) -> MatchStateDto {
    match match_state {
        MatchState::Playing => MatchStateDto::Playing,
        MatchState::BodyReported(_) => MatchStateDto::BodyReported,
        MatchState::Meeting(state) => match state.phase {
            MeetingPhase::Discussion => MatchStateDto::MeetingDiscussion,
            MeetingPhase::Results => MatchStateDto::MeetingResults,
        },
        MatchState::Verdict(_) => MatchStateDto::Verdict,
        MatchState::EndGame(_) => MatchStateDto::EndGame,
    }
}

fn body_reported_snapshot_to_dto(
    session: &MatchSession,
) -> Option<BodyReportedSnapshotDto> {
    let MatchState::BodyReported(state) = &session.match_state else {
        return None;
    };

    Some(BodyReportedSnapshotDto {
        reporter_network_entity_id: session
            .network_entity_map
            .network_entity_for_local_entity(state.reporter_id),
        corpse_network_entity_id: session
            .network_entity_map
            .network_entity_for_local_entity(state.corpse_id),
        timer_remaining: state.timer_remaining,
    })
}

fn meeting_snapshot_to_dto(session: &MatchSession) -> Option<MeetingSnapshotDto> {
    let MatchState::Meeting(state) = &session.match_state else {
        return None;
    };

    Some(MeetingSnapshotDto {
        phase: meeting_phase_to_dto(state.phase),
        timer_remaining: state.timer_remaining,
        submitted_vote_count: session.network_meeting_votes.len(),
        vote_tally: state.vote_tally.as_ref().map(|tally| {
            vote_tally_to_dto(tally, session)
        }),
    })
}

fn verdict_snapshot_to_dto(session: &MatchSession) -> Option<VerdictSnapshotDto> {
    let MatchState::Verdict(state) = &session.match_state else {
        return None;
    };

    Some(VerdictSnapshotDto {
        timer_remaining: state.timer_remaining,
        outcome: meeting_outcome_to_dto(&state.outcome, session),
    })
}

fn end_game_snapshot_to_dto(session: &MatchSession) -> Option<EndGameSnapshotDto> {
    let MatchState::EndGame(state) = &session.match_state else {
        return None;
    };

    Some(EndGameSnapshotDto {
        outcome: victory_outcome_to_dto(&state.outcome, session),
    })
}

fn meeting_phase_to_dto(phase: MeetingPhase) -> MeetingPhaseDto {
    match phase {
        MeetingPhase::Discussion => MeetingPhaseDto::Discussion,
        MeetingPhase::Results => MeetingPhaseDto::Results,
    }
}

fn vote_tally_to_dto(
    tally: &crate::entities::vote_tally::VoteTally,
    session: &MatchSession,
) -> VoteTallySnapshotDto {
    let mut player_votes = Vec::new();

    for (local_entity_id, votes) in &tally.player_votes {
        if let Some(target_network_player_id) = session
            .network_entity_map
            .network_player_for_local_entity(*local_entity_id)
        {
            player_votes.push(PlayerVoteCountDto {
                target_network_player_id,
                votes: *votes,
            });
        }
    }

    player_votes.sort_by_key(|entry| entry.target_network_player_id.value());

    VoteTallySnapshotDto {
        skip_votes: tally.skip_votes,
        player_votes,
    }
}

fn meeting_outcome_to_dto(
    outcome: &MeetingOutcome,
    session: &MatchSession,
) -> MeetingOutcomeDto {
    match outcome {
        MeetingOutcome::NoElimination => MeetingOutcomeDto::NoElimination,
        MeetingOutcome::Eliminated(local_entity_id) => {
            MeetingOutcomeDto::Eliminated {
                target_network_player_id: session
                    .network_entity_map
                    .network_player_for_local_entity(*local_entity_id),
            }
        }
    }
}

fn victory_reason_to_dto(reason: VictoryReason) -> VictoryReasonDto {
    match reason {
        VictoryReason::AllThreatsEliminated => VictoryReasonDto::AllThreatsEliminated,
        VictoryReason::TasksCompleted => VictoryReasonDto::TasksCompleted,
        VictoryReason::ThreatParity => VictoryReasonDto::ThreatParity,
        VictoryReason::RoleObjective => VictoryReasonDto::RoleObjective,
    }
}

fn victory_outcome_to_dto(
    outcome: &VictoryOutcome,
    session: &MatchSession,
) -> VictoryOutcomeDto {
    match *outcome {
        VictoryOutcome::Robots(reason) => VictoryOutcomeDto::Robots {
            reason: victory_reason_to_dto(reason),
        },
        VictoryOutcome::Threats(reason) => VictoryOutcomeDto::Threats {
            reason: victory_reason_to_dto(reason),
        },
        VictoryOutcome::Neutral { winner, reason } => VictoryOutcomeDto::Neutral {
            winner_network_entity_id: session
                .network_entity_map
                .network_entity_for_local_entity(winner),
            reason: victory_reason_to_dto(reason),
        },
    }
}

fn public_role_data_for_player() -> PublicRoleDataDto {
    PublicRoleDataDto::hidden()
}

#[allow(dead_code)]
fn fallback_network_entity_id(local_entity_id: crate::entities::id::EntityId) -> NetworkEntityId {
    NetworkEntityId::new(local_entity_id as u64)
}
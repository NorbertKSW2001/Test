use std::collections::HashMap;

use macroquad::prelude::*;

use crate::audio::engine::AudioEngine;
use crate::audio::events::AudioEvent;
use crate::entities::entity_manager::EntityManager;
use crate::entities::id::EntityId;
use crate::entities::life_state::LifeState;
use crate::entities::player::Player;
use crate::entities::role::{Role, RoleKind};
use crate::entities::slot_result::{SlotActionResult, SlotAttemptResult};
use crate::entities::vote_tally::VoteTally;
use crate::entities::vote_target::VoteTarget;
use crate::ui::meeting::{MeetingChatMessage, MeetingChatState};
use crate::map::grid::GameGrid;
use crate::map::loader::MapData;
use crate::network::dto::{
    ActivityKindDto,
    ActivityLaunchMessage,
    InputStateMessage,
    LifeStateDto,
    MatchSnapshotMessage,
    MatchStateDto,
    RoleKindDto,
    StartMatchMessage,
    VoteTargetDto,
};
use crate::network::entity_map::NetworkEntityMap;
use crate::network::ids::{NetworkEntityId, NetworkPlayerId};
use crate::network::interpolation::NetworkInterpolationSet;
use crate::rendering::continuous_fov::VisibilityGeometry;
use crate::screens::settings_overlay;
use crate::systems::action_dispatcher::dispatch_slot_action;
use crate::systems::app_state::{
    apply_meeting_outcome,
    enter_body_reported,
    enter_meeting,
    enter_playing,
    enter_verdict,
    resolve_vote,
    schedule_victory_transition,
    MatchState,
    MeetingPhase,
    OverlayState,
    SharedOverlayState,
};
use crate::systems::interaction_channel::InteractionChannel;
use crate::systems::interaction_discovery::populate_interaction_slots_continuous;
use crate::systems::match_setup::{
    default_direct_match_player_specs,
    spawn_match_players,
    MatchPlayerSpec,
    MatchSetupConfig,
    SpawnedMatchPlayers,
};
use crate::systems::slot_input::detect_slot_input;
use crate::systems::slot_verification::verify_slot_attempt;
use crate::systems::victory::VictoryConfig;
use crate::tasks::activity::{
    ActiveActivity,
    ActivityKind,
    ActivityLaunchSpec,
};
use crate::tasks::manager::Task;

const NETWORK_CORPSE_ID_OFFSET: u64 = 100_000;
const TASK_LIST_SIZE: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchAuthorityMode {
    Offline,
    NetworkHost,
    NetworkClient,
}

impl MatchAuthorityMode {
    pub fn is_authoritative(self) -> bool {
        matches!(self, Self::Offline | Self::NetworkHost)
    }

    pub fn is_client(self) -> bool {
        matches!(self, Self::NetworkClient)
    }

    pub fn is_network_host(self) -> bool {
        matches!(self, Self::NetworkHost)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NetworkPlayerRoleRecord {
    pub network_player_id: NetworkPlayerId,
    pub role_kind: RoleKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum HostInteractionAttemptResult {
    Dispatched {
        network_player_id: NetworkPlayerId,
        entity_id: EntityId,
        channel: InteractionChannel,
        action_result: SlotActionResult,
    },
    Rejected {
        network_player_id: NetworkPlayerId,
        channel: InteractionChannel,
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostVoteSelectionResult {
    Recorded {
        voter_network_player_id: NetworkPlayerId,
        target: Option<VoteTargetDto>,
    },
    Rejected {
        voter_network_player_id: NetworkPlayerId,
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostActivityCompletionResult {
    Completed {
        network_player_id: NetworkPlayerId,
        entity_id: EntityId,
        object_id: String,
        list_completed: bool,
    },
    Rejected {
        network_player_id: NetworkPlayerId,
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletedLocalActivity {
    pub kind: ActivityKind,
    pub object_id: String,
    pub activity_type: String,
}

pub struct MatchSession {
    pub entity_manager: EntityManager,
    pub local_player_id: EntityId,
    pub network_entity_map: NetworkEntityMap,
    pub interpolation: NetworkInterpolationSet,
    pub network_player_roles: Vec<NetworkPlayerRoleRecord>,
    pub network_meeting_votes: HashMap<NetworkPlayerId, VoteTargetDto>,
    pub meeting_chat: MeetingChatState,
    pub pending_local_meeting_chat: Vec<String>,
    pub match_state: MatchState,
    pub overlay_state: OverlayState,
    pub active_activity: Option<ActiveActivity>,
    pub pending_transition: Option<MatchState>,
    pub audio_events: Vec<AudioEvent>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InMatchOutcome {
    Continue,
    ReturnToLobby,
}

pub fn create_match_session(
    map_data: &MapData,
    setup_config: &MatchSetupConfig,
) -> MatchSession {
    let specs = default_direct_match_player_specs();
    create_match_session_from_specs(map_data, setup_config, &specs)
}

pub fn create_match_session_from_specs(
    map_data: &MapData,
    setup_config: &MatchSetupConfig,
    player_specs: &[MatchPlayerSpec],
) -> MatchSession {
    let mut entity_manager = EntityManager::new();

    let spawned_players = spawn_match_players(
        &mut entity_manager,
        map_data,
        setup_config,
        player_specs,
    );

    let local_player_id = spawned_players.local_player_id;
    let network_entity_map = build_match_network_entity_map(&spawned_players);
    let network_player_roles = build_match_network_player_roles(&spawned_players);

    for player in entity_manager.players.iter_mut() {
        player
            .task_manager
            .generate_new_list(&map_data.interactables, TASK_LIST_SIZE);
    }

    MatchSession {
        entity_manager,
        local_player_id,
        network_entity_map,
        interpolation: NetworkInterpolationSet::default(),
        network_player_roles,
        network_meeting_votes: HashMap::new(),
        meeting_chat: MeetingChatState::new(),
        pending_local_meeting_chat: Vec::new(),
        match_state: MatchState::Playing,
        overlay_state: OverlayState::None,
        active_activity: None,
        pending_transition: None,
        audio_events: Vec::new(),
    }
}

pub fn create_client_match_session_from_start_match(
    map_data: &MapData,
    start_match: &StartMatchMessage,
) -> MatchSession {
    create_client_match_session_from_snapshot(
        map_data,
        &start_match.initial_snapshot,
        start_match.local_player_id,
        start_match.private_role,
    )
}

pub fn private_role_for_network_player(
    session: &MatchSession,
    network_player_id: NetworkPlayerId,
) -> Option<RoleKind> {
    session
        .network_player_roles
        .iter()
        .find(|record| record.network_player_id == network_player_id)
        .map(|record| record.role_kind)
}

pub fn apply_match_input_to_network_player(
    session: &mut MatchSession,
    network_player_id: NetworkPlayerId,
    input: &InputStateMessage,
    grid: &GameGrid,
) -> bool {
    let Some(entity_id) = session
        .network_entity_map
        .local_entity_for_network_player(network_player_id)
    else {
        return false;
    };

    let Some(player) = session.entity_manager.get_player_mut(entity_id) else {
        return false;
    };

    if !player.is_alive() {
        return false;
    }

    if !matches!(session.match_state, MatchState::Playing) {
        return false;
    }

    let dt = input.dt_hint.clamp(0.0, 0.10);

    let mut dx = 0.0;
    let mut dy = 0.0;

    if input.up {
        dy += player.speed * dt;
    }
    if input.down {
        dy -= player.speed * dt;
    }
    if input.left {
        dx -= player.speed * dt;
    }
    if input.right {
        dx += player.speed * dt;
    }

    player.actor.apply_movement(dx, dy, grid);
    player.task_manager.update_navigation(player.x, player.y);

    true
}

pub fn execute_host_interaction_attempt_for_network_player(
    session: &mut MatchSession,
    network_player_id: NetworkPlayerId,
    channel: InteractionChannel,
    map_data: &MapData,
    game_grid: &GameGrid,
    visibility_geometry: &VisibilityGeometry,
    victory_config: VictoryConfig,
) -> HostInteractionAttemptResult {
    if !matches!(session.match_state, MatchState::Playing) {
        return HostInteractionAttemptResult::Rejected {
            network_player_id,
            channel,
            reason: "Match is not in Playing state".to_string(),
        };
    }

    if !matches!(session.overlay_state, OverlayState::None) {
        return HostInteractionAttemptResult::Rejected {
            network_player_id,
            channel,
            reason: "Interaction rejected because an overlay is active".to_string(),
        };
    }

    let Some(entity_id) = session
        .network_entity_map
        .local_entity_for_network_player(network_player_id)
    else {
        return HostInteractionAttemptResult::Rejected {
            network_player_id,
            channel,
            reason: format!(
                "No local entity mapped for NetworkPlayerId {}",
                network_player_id.value()
            ),
        };
    };

    let Some(player) = session.entity_manager.get_player(entity_id) else {
        return HostInteractionAttemptResult::Rejected {
            network_player_id,
            channel,
            reason: "Mapped player entity does not exist".to_string(),
        };
    };

    if !player.is_alive() {
        return HostInteractionAttemptResult::Rejected {
            network_player_id,
            channel,
            reason: "Player is not alive".to_string(),
        };
    }

    let slots = populate_interaction_slots_continuous(
        player,
        &session.entity_manager,
        &map_data.interactables,
        game_grid,
        visibility_geometry,
        &player.task_manager,
    );

    let verification = verify_slot_attempt(channel, player, &slots);
    if verification != SlotAttemptResult::Success {
        return HostInteractionAttemptResult::Rejected {
            network_player_id,
            channel,
            reason: format!("Slot verification failed: {}", verification),
        };
    }

    let action_result = dispatch_slot_action(
        channel,
        &slots,
        entity_id,
        &mut session.entity_manager,
        &mut session.audio_events,
    );

    handle_dispatched_slot_action_result(
        session,
        &action_result,
        MatchAuthorityMode::NetworkHost,
        victory_config,
        false,
    );

    HostInteractionAttemptResult::Dispatched {
        network_player_id,
        entity_id,
        channel,
        action_result,
    }
}

pub fn apply_remote_activity_launch(
    session: &mut MatchSession,
    launch: &ActivityLaunchMessage,
) {
    if !matches!(session.match_state, MatchState::Playing) {
        println!(
            "[ACTIVITY] Ignoring ActivityLaunch because match is not Playing"
        );
        return;
    }

    let spec = ActivityLaunchSpec {
        kind: activity_kind_from_dto(launch.kind),
        object_id: launch.object_id.clone(),
        activity_type: launch.activity_type.clone(),
    };

    println!(
        "[ACTIVITY] Launching remote activity kind={:?} object={} type={}",
        spec.kind,
        spec.object_id,
        spec.activity_type
    );

    session.active_activity = Some(ActiveActivity::from_launch_spec(spec));
    session.overlay_state = OverlayState::Activity;
}

pub fn take_completed_local_activity_completion(
    session: &mut MatchSession,
) -> Option<CompletedLocalActivity> {
    let completed = session
        .active_activity
        .as_ref()
        .map(|activity| activity.completed())
        .unwrap_or(false);

    if !completed {
        return None;
    }

    let activity = session.active_activity.take()?;
    session.overlay_state = OverlayState::None;

    if !activity.should_submit_completion_to_host() {
        return None;
    }

    Some(CompletedLocalActivity {
        kind: activity.kind(),
        object_id: activity.object_id().to_string(),
        activity_type: activity.activity_type().to_string(),
    })
}

pub fn apply_host_activity_completion_for_network_player(
    session: &mut MatchSession,
    network_player_id: NetworkPlayerId,
    kind: ActivityKind,
    object_id: &str,
    activity_type: &str,
    map_data: &MapData,
    victory_config: VictoryConfig,
) -> HostActivityCompletionResult {
    if !matches!(session.match_state, MatchState::Playing) {
        return HostActivityCompletionResult::Rejected {
            network_player_id,
            reason: "Activity completion rejected because match is not Playing".to_string(),
        };
    }

    let Some(entity_id) = session
        .network_entity_map
        .local_entity_for_network_player(network_player_id)
    else {
        return HostActivityCompletionResult::Rejected {
            network_player_id,
            reason: "Activity completion rejected because player is not mapped".to_string(),
        };
    };

    match complete_activity_for_entity(
        session,
        entity_id,
        kind,
        object_id,
        activity_type,
        map_data,
        victory_config,
    ) {
        Ok(list_completed) => HostActivityCompletionResult::Completed {
            network_player_id,
            entity_id,
            object_id: object_id.to_string(),
            list_completed,
        },
        Err(reason) => HostActivityCompletionResult::Rejected {
            network_player_id,
            reason,
        },
    }
}

pub fn apply_network_vote_selection(
    session: &mut MatchSession,
    voter_network_player_id: NetworkPlayerId,
    target: Option<VoteTargetDto>,
) -> HostVoteSelectionResult {
    let MatchState::Meeting(meeting_state) = &session.match_state else {
        return HostVoteSelectionResult::Rejected {
            voter_network_player_id,
            reason: "Vote rejected because match is not in Meeting state".to_string(),
        };
    };

    if !matches!(meeting_state.phase, MeetingPhase::Discussion) {
        return HostVoteSelectionResult::Rejected {
            voter_network_player_id,
            reason: "Vote rejected because discussion phase is over".to_string(),
        };
    }

    let Some(voter_entity_id) = session
        .network_entity_map
        .local_entity_for_network_player(voter_network_player_id)
    else {
        return HostVoteSelectionResult::Rejected {
            voter_network_player_id,
            reason: "Vote rejected because voter is not mapped".to_string(),
        };
    };

    let Some(voter) = session.entity_manager.get_player(voter_entity_id) else {
        return HostVoteSelectionResult::Rejected {
            voter_network_player_id,
            reason: "Vote rejected because voter entity does not exist".to_string(),
        };
    };

    if !crate::ui::meeting::vote_eligible(voter) {
        return HostVoteSelectionResult::Rejected {
            voter_network_player_id,
            reason: "Vote rejected because voter is not alive".to_string(),
        };
    }

    if let Some(VoteTargetDto::Player {
        target_network_player_id,
    }) = target
    {
        let Some(target_entity_id) = session
            .network_entity_map
            .local_entity_for_network_player(target_network_player_id)
        else {
            return HostVoteSelectionResult::Rejected {
                voter_network_player_id,
                reason: "Vote rejected because target is not mapped".to_string(),
            };
        };

        let Some(target_player) = session.entity_manager.get_player(target_entity_id) else {
            return HostVoteSelectionResult::Rejected {
                voter_network_player_id,
                reason: "Vote rejected because target entity does not exist".to_string(),
            };
        };

        if !crate::ui::meeting::vote_eligible(target_player) {
            return HostVoteSelectionResult::Rejected {
                voter_network_player_id,
                reason: "Vote rejected because target is not vote eligible".to_string(),
            };
        }
    }

    match target {
        Some(vote_target) => {
            session
                .network_meeting_votes
                .insert(voter_network_player_id, vote_target);
        }
        None => {
            session
                .network_meeting_votes
                .remove(&voter_network_player_id);
        }
    }

    HostVoteSelectionResult::Recorded {
        voter_network_player_id,
        target,
    }
}

pub fn current_local_meeting_vote_target_dto(
    session: &MatchSession,
) -> Option<VoteTargetDto> {
    let MatchState::Meeting(meeting_state) = &session.match_state else {
        return None;
    };

    if !matches!(meeting_state.phase, MeetingPhase::Discussion) {
        return None;
    }

    let Some(local_player) = session.entity_manager.get_player(session.local_player_id) else {
        return None;
    };

    if !crate::ui::meeting::vote_eligible(local_player) {
        return None;
    }

    let selected_vote = meeting_state.selected_vote?;

    match selected_vote {
        VoteTarget::Skip => Some(VoteTargetDto::Skip),
        VoteTarget::Player(local_entity_id) => {
            let target_player = session.entity_manager.get_player(local_entity_id)?;
            if !crate::ui::meeting::vote_eligible(target_player) {
                return None;
            }

            let target_network_player_id = session
                .network_entity_map
                .network_player_for_local_entity(local_entity_id)?;

            Some(VoteTargetDto::Player {
                target_network_player_id,
            })
        }
    }
}

pub fn take_pending_local_meeting_chat(session: &mut MatchSession) -> Option<String> {
    if session.pending_local_meeting_chat.is_empty() {
        None
    } else {
        Some(session.pending_local_meeting_chat.remove(0))
    }
}

pub fn append_meeting_chat_message_for_network_player(
    session: &mut MatchSession,
    sender_network_player_id: NetworkPlayerId,
    text: String,
) -> bool {
    let Some(sender_entity_id) = session.network_entity_map.local_entity_for_network_player(sender_network_player_id) else {
        return false;
    };
    let Some(sender) = session.entity_manager.get_player(sender_entity_id) else {
        return false;
    };
    session.meeting_chat.append_message(MeetingChatMessage {
        sender_entity_id,
        sender_name: sender.name.clone(),
        sender_life_state: sender.life_state,
        text,
    });
    true
}

pub fn network_meeting_chat_sender_is_ghost(
    session: &MatchSession,
    sender_network_player_id: NetworkPlayerId,
) -> Option<bool> {
    let sender_entity_id = session.network_entity_map.local_entity_for_network_player(sender_network_player_id)?;
    let sender = session.entity_manager.get_player(sender_entity_id)?;
    Some(!matches!(sender.life_state, LifeState::Alive))
}


fn handle_dispatched_slot_action_result(
    session: &mut MatchSession,
    action_result: &SlotActionResult,
    authority_mode: MatchAuthorityMode,
    victory_config: VictoryConfig,
    open_activity_locally: bool,
) {
    match action_result {
        SlotActionResult::LaunchActivity { spec } => {
            if open_activity_locally {
                println!(
                    "[ACTIVITY] Opening local activity kind={:?} object={} type={}",
                    spec.kind,
                    spec.object_id,
                    spec.activity_type
                );

                session.active_activity = Some(ActiveActivity::from_launch_spec(spec.clone()));
                session.overlay_state = OverlayState::Activity;
            }
        }

        SlotActionResult::Reported {
            reporter_id,
            corpse_id,
        } => {
            session.pending_transition = Some(enter_body_reported(*reporter_id, *corpse_id));
            session.active_activity = None;
            session.overlay_state = OverlayState::None;
            session.network_meeting_votes.clear();
        }

        SlotActionResult::Killed {
            corpse_id,
            ..
        } => {
            if authority_mode.is_network_host() {
                register_host_spawned_corpse_network_entity(session, *corpse_id);
            }

            schedule_victory_transition(
                &mut session.pending_transition,
                &session.entity_manager,
                victory_config,
            );
        }

        SlotActionResult::None => {}
    }
}

fn register_host_spawned_corpse_network_entity(
    session: &mut MatchSession,
    corpse_entity_id: EntityId,
) -> Option<NetworkEntityId> {
    if let Some(existing_network_entity_id) = session
        .network_entity_map
        .network_entity_for_local_entity(corpse_entity_id)
    {
        return Some(existing_network_entity_id);
    }

    let network_entity_id =
        NetworkEntityId::new(NETWORK_CORPSE_ID_OFFSET + corpse_entity_id as u64);

    match session
        .network_entity_map
        .register_entity(network_entity_id, corpse_entity_id)
    {
        Ok(()) => Some(network_entity_id),
        Err(error) => {
            println!(
                "[NETWORK] Failed to register corpse EntityId({}) as NetworkEntityId({}): {:?}",
                corpse_entity_id,
                network_entity_id.value(),
                error
            );
            None
        }
    }
}

pub fn push_match_snapshot_interpolation_samples(
    session: &mut MatchSession,
    snapshot: &MatchSnapshotMessage,
    received_time_seconds: f32,
) {
    let active_entities: Vec<NetworkEntityId> = snapshot
        .players
        .iter()
        .map(|player| player.network_entity_id)
        .collect();

    for player in &snapshot.players {
        session.interpolation.push_sample(
            player.network_entity_id,
            snapshot.tick,
            received_time_seconds,
            player.x,
            player.y,
        );
    }

    session.interpolation.retain_entities(&active_entities);
}

pub fn apply_match_interpolated_transforms(
    session: &mut MatchSession,
    now_seconds: f32,
) {
    let player_records: Vec<(NetworkEntityId, EntityId)> = session
        .entity_manager
        .players()
        .filter_map(|player| {
            let entity_id = player.actor.entity_id;
            let network_entity_id = session
                .network_entity_map
                .network_entity_for_local_entity(entity_id)?;
            Some((network_entity_id, entity_id))
        })
        .collect();

    for (network_entity_id, local_entity_id) in player_records {
        let Some(transform) = session.interpolation.sample(network_entity_id, now_seconds) else {
            continue;
        };

        if let Some(player) = session.entity_manager.get_player_mut(local_entity_id) {
            player.actor.x = transform.x;
            player.actor.y = transform.y;
        }
    }
}

fn create_client_match_session_from_snapshot(
    _map_data: &MapData,
    snapshot: &MatchSnapshotMessage,
    local_network_player_id: NetworkPlayerId,
    private_role: RoleKindDto,
) -> MatchSession {
    let mut entity_manager = EntityManager::new();
    let mut network_entity_map = NetworkEntityMap::new();

    let private_role_kind = role_kind_from_dto(private_role);
    let mut local_player_id: Option<EntityId> = None;
    let mut network_player_roles = Vec::new();

    for player_snapshot in &snapshot.players {
        let entity_id = entity_manager.id_generator.generate();

        let role = if player_snapshot.network_player_id == local_network_player_id {
            Role::from_kind(private_role_kind)
        } else {
            Role::robot()
        };

        let mut player = Player::with_name(
            entity_id,
            player_snapshot.x,
            player_snapshot.y,
            role,
            player_snapshot.name.clone(),
        );

        player.life_state = life_state_from_dto(player_snapshot.life_state);

        let tasks: Vec<Task> = player_snapshot
            .active_tasks
            .iter()
            .map(|task| Task {
                object_id: task.object_id.clone(),
                task_type: task.task_type.clone(),
                is_completed: task.is_completed,
            })
            .collect();

        player
            .task_manager
            .replace_task_list(tasks, player_snapshot.task_lists_completed);

        entity_manager.add_player(player);

        network_entity_map
            .register_player_entity(
                player_snapshot.network_player_id,
                player_snapshot.network_entity_id,
                entity_id,
            )
            .expect("Client match player registration should not conflict");

        if player_snapshot.network_player_id == local_network_player_id {
            local_player_id = Some(entity_id);
            network_player_roles.push(NetworkPlayerRoleRecord {
                network_player_id: local_network_player_id,
                role_kind: private_role_kind,
            });
        }
    }

    let local_player_id = local_player_id.unwrap_or_else(|| {
        entity_manager
            .players()
            .next()
            .map(|player| player.actor.entity_id)
            .expect("Client match snapshot must contain at least one player")
    });

    MatchSession {
        entity_manager,
        local_player_id,
        network_entity_map,
        interpolation: NetworkInterpolationSet::default(),
        network_player_roles,
        network_meeting_votes: HashMap::new(),
        meeting_chat: MeetingChatState::new(),
        pending_local_meeting_chat: Vec::new(),
        match_state: match_state_from_dto(snapshot.match_state),
        overlay_state: OverlayState::None,
        active_activity: None,
        pending_transition: None,
        audio_events: Vec::new(),
    }
}

fn build_match_network_entity_map(
    spawned_players: &SpawnedMatchPlayers,
) -> NetworkEntityMap {
    let mut network_entity_map = NetworkEntityMap::new();

    for (index, spawned_player) in spawned_players.players.iter().enumerate() {
        let network_id_value = (index + 1) as u64;
        let network_player_id = NetworkPlayerId::new(network_id_value);
        let network_entity_id = NetworkEntityId::new(network_id_value);

        network_entity_map
            .register_player_entity(
                network_player_id,
                network_entity_id,
                spawned_player.entity_id,
            )
            .expect("Match network entity registration should not conflict");
    }

    network_entity_map
}

fn build_match_network_player_roles(
    spawned_players: &SpawnedMatchPlayers,
) -> Vec<NetworkPlayerRoleRecord> {
    spawned_players
        .players
        .iter()
        .enumerate()
        .map(|(index, spawned_player)| NetworkPlayerRoleRecord {
            network_player_id: NetworkPlayerId::new((index + 1) as u64),
            role_kind: spawned_player.role_kind,
        })
        .collect()
}

fn role_kind_from_dto(role_kind: RoleKindDto) -> RoleKind {
    match role_kind {
        RoleKindDto::Robot => RoleKind::Robot,
        RoleKindDto::Virus => RoleKind::Virus,
    }
}

fn life_state_from_dto(life_state: LifeStateDto) -> LifeState {
    match life_state {
        LifeStateDto::Alive => LifeState::Alive,
        LifeStateDto::Dead => LifeState::Dead,
        LifeStateDto::Ghost => LifeState::Ghost,
    }
}

fn match_state_from_dto(match_state: MatchStateDto) -> MatchState {
    match match_state {
        MatchStateDto::Playing => MatchState::Playing,
        MatchStateDto::BodyReported => MatchState::Playing,
        MatchStateDto::MeetingDiscussion => MatchState::Playing,
        MatchStateDto::MeetingResults => MatchState::Playing,
        MatchStateDto::Verdict => MatchState::Playing,
        MatchStateDto::EndGame => MatchState::Playing,
    }
}

pub fn update_and_render(
    session: &mut MatchSession,
    dt: f32,
    map_data: &MapData,
    game_grid: &GameGrid,
    visibility_geometry: &VisibilityGeometry,
    audio_engine: &mut Option<AudioEngine>,
    victory_config: VictoryConfig,
    shared_overlay_state: &mut SharedOverlayState,
    authority_mode: MatchAuthorityMode,
) -> InMatchOutcome {
    if shared_overlay_state.is_open() {
        render_match(session, map_data, game_grid, visibility_geometry, authority_mode);
        settings_overlay::update_and_render(shared_overlay_state);
        process_match_audio(session, audio_engine, game_grid);
        return InMatchOutcome::Continue;
    }

    if is_key_pressed(KeyCode::F10) {
        *shared_overlay_state = SharedOverlayState::Settings;
        return InMatchOutcome::Continue;
    }

    update_match_logic(
        session,
        dt,
        map_data,
        game_grid,
        visibility_geometry,
        victory_config,
        authority_mode,
    );

    render_match(session, map_data, game_grid, visibility_geometry, authority_mode);

    if is_key_pressed(KeyCode::F1) {
        crate::rendering::toggle_navigation_debug();
    }

    if matches!(session.match_state, MatchState::EndGame(_)) {
        if is_key_pressed(KeyCode::Enter) {
            println!("[ENDGAME] ENTER pressed — returning to lobby");
            return InMatchOutcome::ReturnToLobby;
        }
    }

    process_match_audio(session, audio_engine, game_grid);

    InMatchOutcome::Continue
}

fn update_match_logic(
    session: &mut MatchSession,
    dt: f32,
    map_data: &MapData,
    game_grid: &GameGrid,
    visibility_geometry: &VisibilityGeometry,
    victory_config: VictoryConfig,
    authority_mode: MatchAuthorityMode,
) {
    update_state_and_movement(
        session,
        dt,
        map_data,
        game_grid,
        victory_config,
        authority_mode,
    );

    update_overlay_logic(session, map_data, victory_config, authority_mode);

    process_interactions(
        session,
        map_data,
        game_grid,
        visibility_geometry,
        victory_config,
        authority_mode,
    );
}

fn update_state_and_movement(
    session: &mut MatchSession,
    dt: f32,
    map_data: &MapData,
    game_grid: &GameGrid,
    victory_config: VictoryConfig,
    authority_mode: MatchAuthorityMode,
) {
    let mut freeze_network_meeting_votes_now = false;

    if matches!(session.overlay_state, OverlayState::None) {
        match session.match_state {
            MatchState::Playing => {
                if authority_mode.is_authoritative() {
                    if let Some(player) = session
                        .entity_manager
                        .local_player_mut(session.local_player_id)
                    {
                        player.update(dt, game_grid);
                    }
                }
            }

            MatchState::BodyReported(ref mut state) => {
                state.timer_remaining = (state.timer_remaining - dt).max(0.0);

                if authority_mode.is_authoritative() && state.timer_remaining <= 0.0 {
                    println!("[MEETING] BodyReported timer expired, entering Meeting");
                    session.pending_transition = Some(enter_meeting());
                }
            }

            MatchState::Meeting(ref mut state) => {
                match state.phase {
                    MeetingPhase::Discussion => {
                        state.timer_remaining = (state.timer_remaining - dt).max(0.0);

                        if authority_mode.is_authoritative() && state.timer_remaining <= 0.0 {
                            if authority_mode.is_network_host() {
                                freeze_network_meeting_votes_now = true;
                            } else {
                                let frozen = state.freeze_votes();
                                if frozen {
                                    println!(
                                        "[MEETING] Discussion ended, entering Results phase"
                                    );
                                }
                            }
                        }
                    }

                    MeetingPhase::Results => {
                        state.timer_remaining = (state.timer_remaining - dt).max(0.0);

                        if authority_mode.is_authoritative() && state.timer_remaining <= 0.0 {
                            println!("[MEETING] Results timer expired, resolving vote");
                            if let Some(tally) = &state.vote_tally {
                                let outcome = resolve_vote(tally);
                                println!("[DEBUG] MeetingOutcome = {:?}", outcome);
                                session.pending_transition = Some(enter_verdict(outcome));
                            } else {
                                session.pending_transition = Some(enter_playing());
                            }
                        }
                    }
                }
            }

            MatchState::Verdict(ref mut state) => {
                state.timer_remaining = (state.timer_remaining - dt).max(0.0);

                if authority_mode.is_authoritative() && state.timer_remaining <= 0.0 {
                    apply_meeting_outcome(
                        state.outcome.clone(),
                        &mut session.entity_manager,
                        session.local_player_id,
                    );

                    schedule_victory_transition(
                        &mut session.pending_transition,
                        &session.entity_manager,
                        victory_config,
                    );

                    if session.pending_transition.is_none() {
                        session.pending_transition = Some(enter_playing());
                    }
                }
            }

            MatchState::EndGame(_) => {}
        }

        if freeze_network_meeting_votes_now {
            freeze_network_meeting_votes(session);
        }

        if authority_mode.is_authoritative() {
            if let Some(next) = session.pending_transition.take() {
                if matches!(next, MatchState::Meeting(_)) {
                    session.network_meeting_votes.clear();
                    session.meeting_chat.clear_for_new_meeting();
                    session.pending_local_meeting_chat.clear();
                    session.active_activity = None;
                    session.overlay_state = OverlayState::None;
                }

                if matches!(next, MatchState::Playing | MatchState::Verdict(_) | MatchState::EndGame(_)) {
                    session.network_meeting_votes.clear();
                    session.meeting_chat.clear_for_new_meeting();
                    session.pending_local_meeting_chat.clear();
                    session.active_activity = None;
                    session.overlay_state = OverlayState::None;
                }

                session.match_state = next;
            }
        }
    }

    let _ = map_data;
}

fn freeze_network_meeting_votes(session: &mut MatchSession) {
    let mut tally = VoteTally::default();

    let alive_voters: Vec<(EntityId, NetworkPlayerId)> = session
        .entity_manager
        .players()
        .filter(|player| crate::ui::meeting::vote_eligible(player))
        .filter_map(|player| {
            let local_entity_id = player.actor.entity_id;
            let network_player_id = session
                .network_entity_map
                .network_player_for_local_entity(local_entity_id)?;
            Some((local_entity_id, network_player_id))
        })
        .collect();

    let host_network_player_id = session
        .network_entity_map
        .network_player_for_local_entity(session.local_player_id);

    let host_selected_vote = match &session.match_state {
        MatchState::Meeting(state) => state.selected_vote,
        _ => None,
    };

    for (_voter_entity_id, voter_network_player_id) in alive_voters {
        let vote_target = if Some(voter_network_player_id) == host_network_player_id {
            host_selected_vote
                .and_then(|target| local_vote_target_to_countable_vote(session, target))
        } else {
            session
                .network_meeting_votes
                .get(&voter_network_player_id)
                .copied()
                .and_then(|target| network_vote_target_to_countable_vote(session, target))
        };

        match vote_target.unwrap_or(CountableVoteTarget::Skip) {
            CountableVoteTarget::Skip => {
                tally.skip_votes += 1;
            }
            CountableVoteTarget::Player(target_entity_id) => {
                *tally.player_votes.entry(target_entity_id).or_insert(0) += 1;
            }
        }
    }

    println!(
        "[MEETING] Network votes frozen. Tally: skip={}, player_votes={:?}",
        tally.skip_votes,
        tally.player_votes
    );

    if let MatchState::Meeting(state) = &mut session.match_state {
        state.vote_tally = Some(tally);
        state.phase = MeetingPhase::Results;
        state.timer_remaining = 5.0;
    }

    session.network_meeting_votes.clear();
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CountableVoteTarget {
    Skip,
    Player(EntityId),
}

fn local_vote_target_to_countable_vote(
    session: &MatchSession,
    target: VoteTarget,
) -> Option<CountableVoteTarget> {
    match target {
        VoteTarget::Skip => Some(CountableVoteTarget::Skip),
        VoteTarget::Player(entity_id) => {
            let player = session.entity_manager.get_player(entity_id)?;
            if crate::ui::meeting::vote_eligible(player) {
                Some(CountableVoteTarget::Player(entity_id))
            } else {
                None
            }
        }
    }
}

fn network_vote_target_to_countable_vote(
    session: &MatchSession,
    target: VoteTargetDto,
) -> Option<CountableVoteTarget> {
    match target {
        VoteTargetDto::Skip => Some(CountableVoteTarget::Skip),
        VoteTargetDto::Player {
            target_network_player_id,
        } => {
            let entity_id = session
                .network_entity_map
                .local_entity_for_network_player(target_network_player_id)?;
            let player = session.entity_manager.get_player(entity_id)?;
            if crate::ui::meeting::vote_eligible(player) {
                Some(CountableVoteTarget::Player(entity_id))
            } else {
                None
            }
        }
    }
}

fn update_overlay_logic(
    session: &mut MatchSession,
    map_data: &MapData,
    victory_config: VictoryConfig,
    authority_mode: MatchAuthorityMode,
) {
    match session.overlay_state {
        OverlayState::None => {}

        OverlayState::Activity => {
            if !matches!(session.match_state, MatchState::Playing) {
                session.active_activity = None;
                session.overlay_state = OverlayState::None;
                return;
            }

            if let Some(activity) = &mut session.active_activity {
                activity.update();
            }

            let completed = session
                .active_activity
                .as_ref()
                .map(|activity| activity.completed())
                .unwrap_or(false);

            if completed && authority_mode.is_authoritative() {
                if let Some(activity) = session.active_activity.take() {
                    let result = complete_activity_for_entity(
                        session,
                        session.local_player_id,
                        activity.kind(),
                        activity.object_id(),
                        activity.activity_type(),
                        map_data,
                        victory_config,
                    );

                    match result {
                        Ok(list_completed) => {
                            println!(
                                "[ACTIVITY] Local authoritative activity completed object={} list_completed={}",
                                activity.object_id(),
                                list_completed
                            );
                        }
                        Err(reason) => {
                            println!(
                                "[ACTIVITY] Local authoritative activity rejected: {}",
                                reason
                            );
                        }
                    }
                }

                session.overlay_state = OverlayState::None;
            }

            if is_key_pressed(KeyCode::Escape) {
                session.active_activity = None;
                session.overlay_state = OverlayState::None;
            }
        }
    }
}

fn complete_activity_for_entity(
    session: &mut MatchSession,
    entity_id: EntityId,
    kind: ActivityKind,
    object_id: &str,
    activity_type: &str,
    map_data: &MapData,
    victory_config: VictoryConfig,
) -> Result<bool, String> {
    if !matches!(session.match_state, MatchState::Playing) {
        return Err("Match is not Playing".to_string());
    }

    if kind != ActivityKind::TaskListTask {
        return Err(format!("Activity kind {:?} is not implemented yet", kind));
    }

    let Some(player) = session.entity_manager.get_player(entity_id) else {
        return Err("Player entity does not exist".to_string());
    };

    if !player.is_alive() {
        return Err("Player is not alive".to_string());
    }

    if !player.task_manager.is_task_active(object_id) {
        return Err(format!(
            "Task-list activity object '{}' is not active for player {}",
            object_id,
            entity_id
        ));
    }

    if !player.task_manager.task_type_matches(object_id, activity_type) {
        return Err(format!(
            "Task-list activity type mismatch for object '{}': expected {:?}, got '{}'",
            object_id,
            player.task_manager.get_task_type(object_id),
            activity_type
        ));
    }

    let contributes_to_task_victory = player.role.contributes_to_task_victory();

    let list_completed = {
        let Some(player) = session.entity_manager.get_player_mut(entity_id) else {
            return Err("Player entity disappeared before completion".to_string());
        };

        player.task_manager.complete_task(object_id)
    };

    if list_completed {
        if contributes_to_task_victory {
            schedule_victory_transition(
                &mut session.pending_transition,
                &session.entity_manager,
                victory_config,
            );
        }

        if session.pending_transition.is_none() {
            if let Some(player) = session.entity_manager.get_player_mut(entity_id) {
                player
                    .task_manager
                    .generate_new_list(&map_data.interactables, TASK_LIST_SIZE);
            }
        }
    }

    Ok(list_completed)
}

fn process_interactions(
    session: &mut MatchSession,
    map_data: &MapData,
    game_grid: &GameGrid,
    visibility_geometry: &VisibilityGeometry,
    victory_config: VictoryConfig,
    authority_mode: MatchAuthorityMode,
) {
    if authority_mode.is_client() {
        return;
    }

    match session.overlay_state {
        OverlayState::None => {
            if matches!(session.match_state, MatchState::Playing) {
                if let Some(player) =
                    session.entity_manager.local_player(session.local_player_id)
                {
                    let slots = populate_interaction_slots_continuous(
                        player,
                        &session.entity_manager,
                        &map_data.interactables,
                        game_grid,
                        visibility_geometry,
                        &player.task_manager,
                    );

                    let input_channel = detect_slot_input();

                    if let Some(channel) = input_channel {
                        let result = verify_slot_attempt(channel, player, &slots);
                        println!("[SLOT] {} {}", channel.display_name(), result);

                        if result == SlotAttemptResult::Success {
                            let action_result = dispatch_slot_action(
                                channel,
                                &slots,
                                session.local_player_id,
                                &mut session.entity_manager,
                                &mut session.audio_events,
                            );

                            handle_dispatched_slot_action_result(
                                session,
                                &action_result,
                                authority_mode,
                                victory_config,
                                true,
                            );
                        }
                    }
                }
            }
        }

        OverlayState::Activity => {}
    }
}

fn render_match(
    session: &mut MatchSession,
    map_data: &MapData,
    game_grid: &GameGrid,
    visibility_geometry: &VisibilityGeometry,
    authority_mode: MatchAuthorityMode,
) {
    if !matches!(
        session.match_state,
        MatchState::Meeting(_) | MatchState::Verdict(_)
    ) {
        crate::rendering::camera::setup_camera(
            &session.entity_manager,
            session.local_player_id,
            map_data,
        );
    }

    match &mut session.match_state {
        MatchState::Playing => {
            crate::rendering::screen::render_gameplay_screen(
                map_data,
                &mut session.entity_manager,
                session.local_player_id,
                game_grid,
                visibility_geometry,
                &session.overlay_state,
                &mut session.active_activity,
            );
        }

        MatchState::BodyReported(state) => {
            crate::rendering::screen::render_body_reported_screen(
                map_data,
                &session.entity_manager,
                session.local_player_id,
                game_grid,
                visibility_geometry,
                state.timer_remaining,
            );
        }

        MatchState::Meeting(state) => {
            update_and_render_meeting_with_chat(
                &session.entity_manager,
                session.local_player_id,
                state,
                &mut session.meeting_chat,
                &mut session.pending_local_meeting_chat,
                authority_mode,
            );
        }

        MatchState::Verdict(state) => {
            let player_name = match &state.outcome {
                crate::entities::meeting_outcome::MeetingOutcome::Eliminated(player_id) => {
                    session
                        .entity_manager
                        .get_player(*player_id)
                        .map(|p| p.name.clone())
                }
                _ => None,
            };

            crate::rendering::screen::render_verdict_screen(
                state.timer_remaining,
                &state.outcome,
                player_name,
            );
        }

        MatchState::EndGame(state) => {
            crate::rendering::screen::render_endgame_screen(
                map_data,
                &mut session.entity_manager,
                session.local_player_id,
                game_grid,
                visibility_geometry,
                &session.overlay_state,
                &mut session.active_activity,
                state,
            );
        }
    }
}


fn update_and_render_meeting_with_chat(
    entity_manager: &EntityManager,
    local_player_id: EntityId,
    meeting_state: &mut crate::systems::app_state::MeetingState,
    chat_state: &mut MeetingChatState,
    pending_local_meeting_chat: &mut Vec<String>,
    authority_mode: MatchAuthorityMode,
) {
    if let Some(submitted_text) = crate::ui::meeting::update_meeting_chat_input(chat_state) {
        pending_local_meeting_chat.push(submitted_text.clone());
        if authority_mode.is_authoritative() {
            if let Some(local_player) = entity_manager.get_player(local_player_id) {
                chat_state.append_message(MeetingChatMessage {
                    sender_entity_id: local_player.actor.entity_id,
                    sender_name: local_player.name.clone(),
                    sender_life_state: local_player.life_state,
                    text: submitted_text,
                });
            }
        }
    }

    let players: Vec<&Player> = entity_manager.players().collect();
    let screen_w = screen_width();
    let screen_h = screen_height();
    let top_h = screen_h * 0.35;
    let bottom_y = top_h;
    let bottom_h = screen_h - top_h;
    let left_w = screen_w / 3.0;
    let right_w = screen_w * 2.0 / 3.0;
    let right_x = left_w;
    let card_layouts = crate::ui::meeting::compute_player_grid_layout(right_x, bottom_y, right_w, bottom_h, &players);

    let local_can_vote = entity_manager
        .get_player(local_player_id)
        .map(crate::ui::meeting::vote_eligible)
        .unwrap_or(false);

    if !chat_state.input_focused
        && local_can_vote
        && matches!(meeting_state.phase, MeetingPhase::Discussion)
        && is_mouse_button_pressed(MouseButton::Left)
    {
        let mouse = mouse_position();
        let mouse_pos = vec2(mouse.0, mouse.1);
        let skip_rect = crate::ui::meeting::skip_vote_control_rect(right_x, bottom_y, right_w);
        if crate::ui::meeting::point_in_card(skip_rect, mouse_pos) {
            meeting_state.selected_vote = Some(VoteTarget::Skip);
        } else {
            for layout in &card_layouts {
                if crate::ui::meeting::point_in_card(layout.rect, mouse_pos) {
                    if let Some(target_player) = entity_manager.get_player(layout.entity_id) {
                        if crate::ui::meeting::vote_eligible(target_player) {
                            meeting_state.selected_vote = Some(VoteTarget::Player(layout.entity_id));
                        }
                    }
                    break;
                }
            }
        }
    }

    crate::ui::meeting::render_meeting_overlay_with_chat(
        meeting_state.timer_remaining,
        &players,
        local_player_id,
        &meeting_state.selected_vote,
        &card_layouts,
        meeting_state.phase,
        &meeting_state.vote_tally,
        local_can_vote,
        chat_state,
    );
}

fn process_match_audio(
    session: &mut MatchSession,
    audio_engine: &mut Option<AudioEngine>,
    game_grid: &GameGrid,
) {
    let (listener_x, listener_y) = session
        .entity_manager
        .local_player(session.local_player_id)
        .map(|p| p.audio_position())
        .unwrap_or((0.0, 0.0));
    if let Some(audio_engine) = audio_engine.as_mut() {
        crate::audio::process_audio_events(
            &mut session.audio_events,
            audio_engine,
            listener_x,
            listener_y,
            game_grid,
        );
    } else {
        session.audio_events.clear();
    }
}

fn activity_kind_from_dto(kind: ActivityKindDto) -> ActivityKind {
    match kind {
        ActivityKindDto::TaskListTask => ActivityKind::TaskListTask,
        ActivityKindDto::RoleAction => ActivityKind::RoleAction,
        ActivityKindDto::WorldAction => ActivityKind::WorldAction,
    }
}
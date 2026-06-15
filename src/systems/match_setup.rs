use crate::entities::entity_manager::EntityManager;
use crate::entities::id::EntityId;
use crate::entities::role::{Faction, Role, RoleKind};
use crate::map::loader::{MapData, SpawnPoint};

pub const PLAYER_SPAWN_ACTOR_SIZE: f32 = 0.8;

#[derive(Debug, Clone)]
pub struct MatchPlayerSpec {
    pub name: String,
    pub is_local: bool,
    pub is_static_test_player: bool,
}

#[derive(Debug, Clone)]
pub struct HostRolePool {
    pub enabled_roles: Vec<RoleKind>,
    pub threat_count: usize,
}

impl HostRolePool {
    pub fn mvp_default() -> Self {
        Self {
            enabled_roles: vec![RoleKind::Robot, RoleKind::Virus],
            threat_count: 1,
        }
    }

    pub fn ensure_mvp_valid(&mut self) {
        if !self.enabled_roles.contains(&RoleKind::Robot) {
            self.enabled_roles.push(RoleKind::Robot);
        }

        if !self.enabled_roles.contains(&RoleKind::Virus) {
            self.enabled_roles.push(RoleKind::Virus);
        }

        self.threat_count = self.threat_count.max(1);
    }

    pub fn robot_role(&self) -> RoleKind {
        self.enabled_roles
            .iter()
            .copied()
            .find(|role| role.default_faction() == Faction::Robot)
            .unwrap_or(RoleKind::Robot)
    }

    pub fn threat_role(&self) -> RoleKind {
        self.enabled_roles
            .iter()
            .copied()
            .find(|role| role.default_faction() == Faction::Threat)
            .unwrap_or(RoleKind::Virus)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoleDebugOverride {
    None,
    ForceLocalRole(RoleKind),
}

#[derive(Debug, Clone)]
pub struct MatchSetupConfig {
    pub host_role_pool: HostRolePool,
    pub debug_override: RoleDebugOverride,
}

#[derive(Debug, Clone)]
pub struct SpawnedMatchPlayerRecord {
    pub entity_id: EntityId,
    pub name: String,
    pub is_local: bool,
    pub is_static_test_player: bool,
    pub role_kind: RoleKind,
    pub spawn_id: String,
    pub spawn_room: String,
    pub spawn_center_x: f32,
    pub spawn_center_y: f32,
    pub actor_x: f32,
    pub actor_y: f32,
}

#[derive(Debug, Clone)]
pub struct SpawnedMatchPlayers {
    pub local_player_id: EntityId,
    pub players: Vec<SpawnedMatchPlayerRecord>,
}

#[derive(Debug, Clone)]
struct AssignedMatchPlayer {
    spec: MatchPlayerSpec,
    role_kind: RoleKind,
    spawn: SpawnPoint,
}

pub fn default_direct_match_player_specs() -> Vec<MatchPlayerSpec> {
    vec![
        MatchPlayerSpec {
            name: "Local Player".to_string(),
            is_local: true,
            is_static_test_player: false,
        },
        MatchPlayerSpec {
            name: "Static Player 2".to_string(),
            is_local: false,
            is_static_test_player: true,
        },
        MatchPlayerSpec {
            name: "Static Player 3".to_string(),
            is_local: false,
            is_static_test_player: true,
        },
        MatchPlayerSpec {
            name: "Static Player 4".to_string(),
            is_local: false,
            is_static_test_player: true,
        },
    ]
}

pub fn spawn_match_players(
    entity_manager: &mut EntityManager,
    map_data: &MapData,
    setup_config: &MatchSetupConfig,
    player_specs: &[MatchPlayerSpec],
) -> SpawnedMatchPlayers {
    assert!(
        !player_specs.is_empty(),
        "Cannot create a match with zero player specs"
    );

    assert!(
        player_specs.iter().any(|spec| spec.is_local),
        "At least one MatchPlayerSpec must be marked as local"
    );

    let assigned_players = assign_players(map_data, setup_config, player_specs);
    let mut local_player_id: Option<EntityId> = None;
    let mut spawned_records = Vec::with_capacity(assigned_players.len());

    for assigned in assigned_players {
        let (actor_x, actor_y) = spawn_center_to_actor_top_left(&assigned.spawn);
        let role = Role::from_kind(assigned.role_kind);
        let player_id = entity_manager.spawn_player(actor_x, actor_y, role);

        if let Some(player) = entity_manager.get_player_mut(player_id) {
            player.name = assigned.spec.name.clone();
        }

        if assigned.spec.is_local {
            local_player_id = Some(player_id);
        }

        println!(
            "[MATCH SETUP] Spawned '{}' local={} static={} role={} faction={:?} spawn='{}' room='{}' centre=({:.2}, {:.2}) actor=({:.2}, {:.2})",
            assigned.spec.name,
            assigned.spec.is_local,
            assigned.spec.is_static_test_player,
            assigned.role_kind.display_name(),
            assigned.role_kind.default_faction(),
            assigned.spawn.id,
            assigned.spawn.room,
            assigned.spawn.x,
            assigned.spawn.y,
            actor_x,
            actor_y,
        );

        spawned_records.push(SpawnedMatchPlayerRecord {
            entity_id: player_id,
            name: assigned.spec.name,
            is_local: assigned.spec.is_local,
            is_static_test_player: assigned.spec.is_static_test_player,
            role_kind: assigned.role_kind,
            spawn_id: assigned.spawn.id,
            spawn_room: assigned.spawn.room,
            spawn_center_x: assigned.spawn.x,
            spawn_center_y: assigned.spawn.y,
            actor_x,
            actor_y,
        });
    }

    SpawnedMatchPlayers {
        local_player_id: local_player_id.expect("Local player should have been spawned"),
        players: spawned_records,
    }
}

fn assign_players(
    map_data: &MapData,
    setup_config: &MatchSetupConfig,
    player_specs: &[MatchPlayerSpec],
) -> Vec<AssignedMatchPlayer> {
    let roles = assign_roles(player_specs, setup_config);
    let spawns = assign_spawns(map_data, player_specs.len());

    player_specs
        .iter()
        .cloned()
        .zip(roles.into_iter())
        .zip(spawns.into_iter())
        .map(|((spec, role_kind), spawn)| AssignedMatchPlayer {
            spec,
            role_kind,
            spawn,
        })
        .collect()
}

fn assign_roles(
    player_specs: &[MatchPlayerSpec],
    setup_config: &MatchSetupConfig,
) -> Vec<RoleKind> {
    let robot_role = setup_config.host_role_pool.robot_role();
    let threat_role = setup_config.host_role_pool.threat_role();

    let mut roles = vec![robot_role; player_specs.len()];

    let local_index = player_specs
        .iter()
        .position(|spec| spec.is_local)
        .expect("At least one local player spec required");

    let mut local_is_forced = false;

    match setup_config.debug_override {
        RoleDebugOverride::None => {}
        RoleDebugOverride::ForceLocalRole(role_kind) => {
            roles[local_index] = role_kind;
            local_is_forced = true;

            println!(
                "[MATCH SETUP] Debug override: local player forced to role={} faction={:?}",
                role_kind.display_name(),
                role_kind.default_faction()
            );
        }
    }

    let desired_threats = setup_config
        .host_role_pool
        .threat_count
        .min(player_specs.len());

    let current_threats = roles
        .iter()
        .filter(|role| role.default_faction() == Faction::Threat)
        .count();

    let additional_threats_needed = desired_threats.saturating_sub(current_threats);

    if additional_threats_needed > 0 {
        let mut candidate_indices: Vec<usize> = (0..player_specs.len())
            .filter(|index| {
                if local_is_forced {
                    *index != local_index
                } else {
                    true
                }
            })
            .filter(|index| roles[*index].default_faction() != Faction::Threat)
            .collect();

        shuffle_usize_vec(&mut candidate_indices);

        for index in candidate_indices.into_iter().take(additional_threats_needed) {
            roles[index] = threat_role;
        }
    }

    roles
}

fn assign_spawns(map_data: &MapData, player_count: usize) -> Vec<SpawnPoint> {
    let mut spawn_points = shuffled_match_spawn_points(map_data);

    if spawn_points.is_empty() {
        spawn_points = fallback_match_spawn_points();
    }

    let mut assigned = Vec::with_capacity(player_count);

    for index in 0..player_count {
        let spawn = spawn_points[index % spawn_points.len()].clone();
        assigned.push(spawn);
    }

    assigned
}

fn spawn_center_to_actor_top_left(spawn: &SpawnPoint) -> (f32, f32) {
    (
        spawn.x - PLAYER_SPAWN_ACTOR_SIZE * 0.5,
        spawn.y - PLAYER_SPAWN_ACTOR_SIZE * 0.5,
    )
}

fn shuffled_match_spawn_points(map_data: &MapData) -> Vec<SpawnPoint> {
    let mut spawn_points: Vec<SpawnPoint> = map_data
        .spawn_points
        .iter()
        .filter(|spawn| spawn.group == "match")
        .cloned()
        .collect();

    if spawn_points.is_empty() {
        spawn_points = map_data.spawn_points.clone();
    }

    if spawn_points.is_empty() {
        println!(
            "[MATCH SETUP] Warning: map '{}' has no spawn_points. Using fallback spawns.",
            map_data.name
        );
    } else {
        shuffle_spawn_points(&mut spawn_points);
    }

    spawn_points
}

fn fallback_match_spawn_points() -> Vec<SpawnPoint> {
    vec![
        SpawnPoint {
            id: "fallback_spawn_1".to_string(),
            room: "Fallback".to_string(),
            group: "match".to_string(),
            x: 20.5,
            y: 5.5,
        },
        SpawnPoint {
            id: "fallback_spawn_2".to_string(),
            room: "Fallback".to_string(),
            group: "match".to_string(),
            x: 22.5,
            y: 5.5,
        },
        SpawnPoint {
            id: "fallback_spawn_3".to_string(),
            room: "Fallback".to_string(),
            group: "match".to_string(),
            x: 24.5,
            y: 5.5,
        },
        SpawnPoint {
            id: "fallback_spawn_4".to_string(),
            room: "Fallback".to_string(),
            group: "match".to_string(),
            x: 26.5,
            y: 5.5,
        },
    ]
}

fn shuffle_spawn_points(spawn_points: &mut Vec<SpawnPoint>) {
    if spawn_points.len() <= 1 {
        return;
    }

    for i in (1..spawn_points.len()).rev() {
        let j = macroquad::rand::gen_range(0, (i + 1) as i32) as usize;
        spawn_points.swap(i, j);
    }
}

fn shuffle_usize_vec(values: &mut Vec<usize>) {
    if values.len() <= 1 {
        return;
    }

    for i in (1..values.len()).rev() {
        let j = macroquad::rand::gen_range(0, (i + 1) as i32) as usize;
        values.swap(i, j);
    }
}
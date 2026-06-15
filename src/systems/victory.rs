use crate::entities::entity_manager::EntityManager;
use crate::entities::id::EntityId;
use crate::entities::life_state::LifeState;
use crate::entities::role::Faction;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FactionCounts {
    alive_robots: u32,
    alive_threats: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VictoryConfig {
    pub task_lists_required: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VictoryReason {
    AllThreatsEliminated,
    TasksCompleted,
    ThreatParity,
    RoleObjective,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VictoryOutcome {
    Robots(VictoryReason),
    Threats(VictoryReason),

    // Kept for future compatibility with rendering/endgame copy.
    // MVP role assignment currently does not produce neutral roles.
    Neutral {
        winner: EntityId,
        reason: VictoryReason,
    },
}

fn count_factions(entity_manager: &EntityManager) -> FactionCounts {
    let mut counts = FactionCounts {
        alive_robots: 0,
        alive_threats: 0,
    };

    for player in entity_manager.players() {
        if player.life_state == LifeState::Alive {
            match player.role.faction {
                Faction::Robot => counts.alive_robots += 1,
                Faction::Threat => counts.alive_threats += 1,
            }
        }
    }

    counts
}

fn total_completed_task_lists(entity_manager: &EntityManager) -> u32 {
    let mut total = 0;

    for player in entity_manager.players() {
        if player.role.faction == Faction::Robot {
            total += player.task_manager.lists_completed;
        }
    }

    total
}

fn check_robot_victory(
    entity_manager: &EntityManager,
    counts: &FactionCounts,
    config: VictoryConfig,
) -> Option<VictoryOutcome> {
    if counts.alive_threats == 0 {
        return Some(VictoryOutcome::Robots(
            VictoryReason::AllThreatsEliminated,
        ));
    }

    let total_tasks = total_completed_task_lists(entity_manager);

    if total_tasks >= config.task_lists_required {
        return Some(VictoryOutcome::Robots(
            VictoryReason::TasksCompleted,
        ));
    }

    None
}

fn check_threat_victory(counts: &FactionCounts) -> Option<VictoryOutcome> {
    if counts.alive_threats > 0 && counts.alive_threats >= counts.alive_robots {
        return Some(VictoryOutcome::Threats(
            VictoryReason::ThreatParity,
        ));
    }

    None
}

pub fn check_victory(
    entity_manager: &EntityManager,
    config: VictoryConfig,
) -> Option<VictoryOutcome> {
    let counts = count_factions(entity_manager);

    println!(
        "[DEBUG] Factions before check_victory: robots={}, threats={}",
        counts.alive_robots,
        counts.alive_threats
    );

    if let Some(outcome) = check_robot_victory(entity_manager, &counts, config) {
        println!("[DEBUG] check_victory returned: {:?}", outcome);
        return Some(outcome);
    }

    if let Some(outcome) = check_threat_victory(&counts) {
        println!("[DEBUG] check_victory returned: {:?}", outcome);
        return Some(outcome);
    }

    println!("[DEBUG] check_victory returned: None");
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::player::Player;
    use crate::entities::role::{Role, RoleKind};

    fn make_player(
        entity_id: EntityId,
        role: Role,
        life_state: LifeState,
        lists_completed: u32,
    ) -> Player {
        let mut player = Player::with_role(entity_id, 0.0, 0.0, role);
        player.life_state = life_state;
        player.task_manager.lists_completed = lists_completed;
        player
    }

    fn make_entity_manager(players: Vec<Player>) -> EntityManager {
        EntityManager {
            id_generator: crate::entities::id::EntityIdGenerator::new(),
            players,
            corpses: Vec::new(),
        }
    }

    #[test]
    fn counts_alive_robots_and_threats() {
        let players = vec![
            make_player(1, Role::robot(), LifeState::Alive, 0),
            make_player(2, Role::robot(), LifeState::Ghost, 0),
            make_player(3, Role::virus(), LifeState::Alive, 0),
        ];

        let em = make_entity_manager(players);
        let counts = count_factions(&em);

        assert_eq!(counts.alive_robots, 1);
        assert_eq!(counts.alive_threats, 1);
    }

    #[test]
    fn robots_win_when_all_threats_eliminated() {
        let players = vec![
            make_player(1, Role::robot(), LifeState::Alive, 0),
            make_player(2, Role::virus(), LifeState::Ghost, 0),
        ];

        let em = make_entity_manager(players);
        let config = VictoryConfig {
            task_lists_required: 10,
        };

        let result = check_victory(&em, config);

        assert_eq!(
            result,
            Some(VictoryOutcome::Robots(
                VictoryReason::AllThreatsEliminated
            ))
        );
    }

    #[test]
    fn robots_win_when_tasks_completed() {
        let players = vec![
            make_player(1, Role::robot(), LifeState::Alive, 10),
            make_player(2, Role::virus(), LifeState::Alive, 0),
        ];

        let em = make_entity_manager(players);
        let config = VictoryConfig {
            task_lists_required: 10,
        };

        let result = check_victory(&em, config);

        assert_eq!(
            result,
            Some(VictoryOutcome::Robots(
                VictoryReason::TasksCompleted
            ))
        );
    }

    #[test]
    fn threats_win_on_parity() {
        let players = vec![
            make_player(1, Role::robot(), LifeState::Alive, 0),
            make_player(2, Role::virus(), LifeState::Alive, 0),
        ];

        let em = make_entity_manager(players);
        let config = VictoryConfig {
            task_lists_required: 10,
        };

        let result = check_victory(&em, config);

        assert_eq!(
            result,
            Some(VictoryOutcome::Threats(
                VictoryReason::ThreatParity
            ))
        );
    }

    #[test]
    fn no_victory_when_robots_outnumber_threats_and_tasks_incomplete() {
        let players = vec![
            make_player(1, Role::robot(), LifeState::Alive, 0),
            make_player(2, Role::robot(), LifeState::Alive, 0),
            make_player(3, Role::virus(), LifeState::Alive, 0),
        ];

        let em = make_entity_manager(players);
        let config = VictoryConfig {
            task_lists_required: 10,
        };

        let result = check_victory(&em, config);

        assert_eq!(result, None);
    }

    #[test]
    fn role_kind_mapping_still_works_for_victory_roles() {
        assert_eq!(RoleKind::Robot.default_faction(), Faction::Robot);
        assert_eq!(RoleKind::Virus.default_faction(), Faction::Threat);
    }
}
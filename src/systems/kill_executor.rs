use crate::entities::action::ActionKind;
use crate::entities::entity_manager::EntityManager;
use crate::entities::id::EntityId;
use crate::entities::life_state::LifeState;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KillExecutionResult {
    Killed {
        killer_id: EntityId,
        victim_id: EntityId,
        corpse_id: EntityId,
    },
    Rejected {
        reason: String,
    },
}

/// Executes a kill action with proper LifeState transitions.
///
/// Execution flow:
/// 1. Validate preconditions.
/// 2. Capture victim position.
/// 3. Spawn corpse at victim position.
/// 4. Transition victim to Dead.
/// 5. Trigger Dead -> Ghost transition.
///
/// Returns a structured result so host-authoritative networking can register
/// the spawned corpse's NetworkEntityId without duplicating kill logic.
pub fn execute_kill(
    killer_id: EntityId,
    victim_id: EntityId,
    entity_manager: &mut EntityManager,
) -> KillExecutionResult {
    if killer_id == victim_id {
        return KillExecutionResult::Rejected {
            reason: "Killer cannot target self".to_string(),
        };
    }

    let Some(killer) = entity_manager.get_player(killer_id) else {
        return KillExecutionResult::Rejected {
            reason: "Killer player entity does not exist".to_string(),
        };
    };

    if !killer.is_alive() {
        return KillExecutionResult::Rejected {
            reason: "Killer is not alive".to_string(),
        };
    }

    if !killer.can(ActionKind::Kill) {
        return KillExecutionResult::Rejected {
            reason: format!("Killer role {:?} cannot kill", killer.role.kind),
        };
    }

    let victim_pos = {
        let Some(victim) = entity_manager.get_player(victim_id) else {
            return KillExecutionResult::Rejected {
                reason: "Victim player entity does not exist".to_string(),
            };
        };

        if !victim.is_alive() {
            return KillExecutionResult::Rejected {
                reason: "Victim is not alive".to_string(),
            };
        }

        (victim.actor.x, victim.actor.y)
    };

    let corpse_id = entity_manager.spawn_corpse(victim_id, victim_pos.0, victim_pos.1);

    if let Some(victim) = entity_manager.get_player_mut(victim_id) {
        victim.set_life_state(LifeState::Dead);
        victim.transition_to_ghost();
    } else {
        return KillExecutionResult::Rejected {
            reason: "Failed to mutate victim after corpse spawn".to_string(),
        };
    }

    KillExecutionResult::Killed {
        killer_id,
        victim_id,
        corpse_id,
    }
}
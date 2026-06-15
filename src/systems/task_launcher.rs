use crate::systems::interaction_slot::InteractionSlots;
use crate::systems::interaction_target::InteractionTarget;
use crate::tasks::manager::TaskManager;

/// Validates whether the Utility slot can launch a task.
///
/// Follows the KillExecutor pattern: pure validation that returns launch data
/// without executing anything. The caller (main.rs) handles the actual state transition.
pub struct TaskLauncher;

impl TaskLauncher {
    /// Attempt to launch a task from the Utility slot.
    /// Returns Some((object_id, task_type)) if launch is valid, None otherwise.
    pub fn attempt_launch(
        slots: &InteractionSlots,
        _player: &crate::entities::player::Player,
        task_manager: &TaskManager,
    ) -> Option<(String, String)> {
        // 1. Check Utility slot has a TaskObject target
        let target = match &slots.utility.target {
            Some(t) if t.is_task_object() => t,
            _ => return None,
        };

        let object_id = match target {
            InteractionTarget::TaskObject(id) => id.clone(),
            _ => return None,
        };

        // 2. Validate task is in player's active task list
        if !task_manager.is_task_active(&object_id) {
            return None;
        }

        // 3. Get task type from the active task
        let task_type = task_manager
            .active_tasks
            .iter()
            .find(|t| t.object_id == object_id)
            .map(|t| t.task_type.clone())
            .unwrap_or_else(|| "HoldTask".to_string());

        Some((object_id, task_type))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::id::EntityId;
    use crate::entities::player::Player;
    use crate::entities::role::Role;
    use crate::systems::interaction_slot::InteractionSlots;
    use crate::systems::interaction_target::InteractionTarget;

    fn make_test_player(id: EntityId) -> Player {
        Player::with_role(id, 0.0, 0.0, Role::robot())
    }

    fn make_slots_with_task_target(object_id: &str) -> InteractionSlots {
        let mut slots = InteractionSlots::new();
        slots.utility.target = Some(InteractionTarget::task_object(object_id));
        slots
    }

    fn make_task_manager_with_task(object_id: &str, task_type: &str) -> TaskManager {
        let mut tm = TaskManager::new();
        tm.active_tasks.push(crate::tasks::manager::Task {
            object_id: object_id.to_string(),
            task_type: task_type.to_string(),
            is_completed: false,
        });
        tm
    }

    /// Test that TaskLauncher returns Some when utility slot has a valid task target
    #[test]
    fn test_launch_valid_target() {
        let player = make_test_player(1);
        let slots = make_slots_with_task_target("wires_01");
        let task_manager = make_task_manager_with_task("wires_01", "HoldTask");

        let result = TaskLauncher::attempt_launch(&slots, &player, &task_manager);

        assert!(result.is_some());
        let (object_id, task_type) = result.unwrap();
        assert_eq!(object_id, "wires_01");
        assert_eq!(task_type, "HoldTask");
    }

    /// Test that TaskLauncher returns None when utility slot has no target
    #[test]
    fn test_launch_no_target() {
        let player = make_test_player(1);
        let slots = InteractionSlots::new();
        let task_manager = TaskManager::new();

        let result = TaskLauncher::attempt_launch(&slots, &player, &task_manager);

        assert!(result.is_none());
    }

    /// Test that TaskLauncher returns None when utility slot targets a player instead of task object
    #[test]
    fn test_launch_wrong_target_type() {
        let player = make_test_player(1);
        let mut slots = InteractionSlots::new();
        slots.utility.target = Some(InteractionTarget::player(2));
        let task_manager = TaskManager::new();

        let result = TaskLauncher::attempt_launch(&slots, &player, &task_manager);

        assert!(result.is_none());
    }

    /// Test that TaskLauncher returns None when task is not in player's active list
    #[test]
    fn test_launch_task_not_in_list() {
        let player = make_test_player(1);
        let slots = make_slots_with_task_target("wires_01");
        let task_manager = make_task_manager_with_task("cables_02", "WireTask");

        let result = TaskLauncher::attempt_launch(&slots, &player, &task_manager);

        assert!(result.is_none());
    }
}

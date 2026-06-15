use crate::entities::player::Player;
use crate::entities::slot_result::SlotAttemptResult;
use crate::systems::interaction_channel::InteractionChannel;
use crate::systems::interaction_slot::InteractionSlots;
use crate::systems::interaction_target::InteractionTarget;

/// Verifies a slot attempt and returns the result.
/// 
/// This function performs verification only — it has no gameplay consequences,
/// no entity state changes, no task launching, no kills, no meetings.
/// 
/// Verification steps:
/// 1. Check slot occupancy (target must be available)
/// 2. Check target type validity for the channel
/// 3. Check player permissions where applicable
pub fn verify_slot_attempt(
    channel: InteractionChannel,
    player: &Player,
    slots: &InteractionSlots,
) -> SlotAttemptResult {
    // Check slot occupancy
    let slot = match slots.get(channel) {
        t if t.is_available() => t,
        _ => return SlotAttemptResult::NoTarget,
    };

    let target = match &slot.target {
        Some(t) => t,
        None => return SlotAttemptResult::NoTarget,
    };

    match channel {
        InteractionChannel::Utility => {
            // Any target counts as success for utility
            SlotAttemptResult::Success
        }
        InteractionChannel::Report => {
            // Report expects a corpse target
            if target.is_corpse() {
                SlotAttemptResult::Success
            } else {
                SlotAttemptResult::InvalidTarget
            }
        }
        InteractionChannel::Faction => {
            // Faction expects a player target AND kill permission
            if target.is_player() && player.can(crate::entities::action::ActionKind::Kill) {
                SlotAttemptResult::Success
            } else if target.is_player() == false && target.is_corpse() == false {
                SlotAttemptResult::InvalidTarget
            } else if target.is_player() == false {
                SlotAttemptResult::InvalidTarget
            } else {
                SlotAttemptResult::PermissionDenied
            }
        }
        InteractionChannel::Role => {
            // Role targeting not implemented yet
            SlotAttemptResult::NoTarget
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::id::EntityId;
    use crate::entities::role::Role;

    fn make_test_player_with_permission() -> Player {
        // Create a player with Kill permission (Virus role)
        let entity_id: EntityId = 1;
        Player::with_role(entity_id, 0.0, 0.0, Role::virus())
    }

    fn make_test_player_without_permission() -> Player {
        // Create a player without Kill permission (Robot role - no Kill action)
        let entity_id: EntityId = 1;
        Player::with_role(entity_id, 0.0, 0.0, Role::robot())
    }

    fn make_slots_with_target(channel: InteractionChannel, target: InteractionTarget) -> InteractionSlots {
        let mut slots = InteractionSlots::new();
        slots.get_mut(channel).target = Some(target);
        slots
    }

    #[test]
    fn test_utility_success_with_task_object() {
        let player = make_test_player_without_permission();
        let mut slots = InteractionSlots::new();
        slots.utility.target = Some(InteractionTarget::task_object("wires_01"));
        
        let result = verify_slot_attempt(InteractionChannel::Utility, &player, &slots);
        assert_eq!(result, SlotAttemptResult::Success);
    }

    #[test]
    fn test_utility_no_target_returns_no_target() {
        let player = make_test_player_without_permission();
        let slots = InteractionSlots::new();
        
        let result = verify_slot_attempt(InteractionChannel::Utility, &player, &slots);
        assert_eq!(result, SlotAttemptResult::NoTarget);
    }

    #[test]
    fn test_report_success_with_corpse() {
        let player = make_test_player_without_permission();
        let mut slots = InteractionSlots::new();
        slots.report.target = Some(InteractionTarget::corpse(42));
        
        let result = verify_slot_attempt(InteractionChannel::Report, &player, &slots);
        assert_eq!(result, SlotAttemptResult::Success);
    }

    #[test]
    fn test_report_invalid_target_with_player() {
        let player = make_test_player_without_permission();
        let mut slots = InteractionSlots::new();
        slots.report.target = Some(InteractionTarget::player(1));
        
        let result = verify_slot_attempt(InteractionChannel::Report, &player, &slots);
        assert_eq!(result, SlotAttemptResult::InvalidTarget);
    }

    #[test]
    fn test_report_no_target_returns_no_target() {
        let player = make_test_player_without_permission();
        let slots = InteractionSlots::new();
        
        let result = verify_slot_attempt(InteractionChannel::Report, &player, &slots);
        assert_eq!(result, SlotAttemptResult::NoTarget);
    }

    #[test]
    fn test_faction_success_with_player_and_permission() {
        let player = make_test_player_with_permission();
        let mut slots = InteractionSlots::new();
        slots.faction.target = Some(InteractionTarget::player(2));
        
        let result = verify_slot_attempt(InteractionChannel::Faction, &player, &slots);
        assert_eq!(result, SlotAttemptResult::Success);
    }

    #[test]
    fn test_faction_permission_denied_without_kill() {
        let player = make_test_player_without_permission();
        let mut slots = InteractionSlots::new();
        slots.faction.target = Some(InteractionTarget::player(2));
        
        let result = verify_slot_attempt(InteractionChannel::Faction, &player, &slots);
        assert_eq!(result, SlotAttemptResult::PermissionDenied);
    }

    #[test]
    fn test_faction_invalid_target_with_corpse() {
        let player = make_test_player_with_permission();
        let mut slots = InteractionSlots::new();
        slots.faction.target = Some(InteractionTarget::corpse(3));
        
        let result = verify_slot_attempt(InteractionChannel::Faction, &player, &slots);
        assert_eq!(result, SlotAttemptResult::InvalidTarget);
    }

    #[test]
    fn test_faction_no_target_returns_no_target() {
        let player = make_test_player_with_permission();
        let slots = InteractionSlots::new();
        
        let result = verify_slot_attempt(InteractionChannel::Faction, &player, &slots);
        assert_eq!(result, SlotAttemptResult::NoTarget);
    }

    #[test]
    fn test_role_always_no_target() {
        let player = make_test_player_with_permission();
        let mut slots = InteractionSlots::new();
        slots.role.target = Some(InteractionTarget::player(5));
        
        let result = verify_slot_attempt(InteractionChannel::Role, &player, &slots);
        assert_eq!(result, SlotAttemptResult::NoTarget);
    }
}

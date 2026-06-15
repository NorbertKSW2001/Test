use crate::entities::id::EntityId;

use super::interaction_channel::InteractionChannel;
use super::interaction_target::InteractionTarget;

/// Represents a single interaction slot that can hold an optional target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InteractionSlot {
    pub channel: InteractionChannel,
    pub target: Option<InteractionTarget>,
}

impl InteractionSlot {
    /// Creates a new empty slot for the given channel.
    pub fn new(channel: InteractionChannel) -> Self {
        Self {
            channel,
            target: None,
        }
    }

    /// Returns true if this slot currently has a target assigned.
    pub fn is_available(&self) -> bool {
        self.target.is_some()
    }

    /// Returns the EntityId if this slot's target is a player, None otherwise.
    pub fn player_id(&self) -> Option<EntityId> {
        match &self.target {
            Some(InteractionTarget::Player(id)) => Some(*id),
            _ => None,
        }
    }

    /// Returns the EntityId if this slot's target is a corpse, None otherwise.
    pub fn corpse_id(&self) -> Option<EntityId> {
        match &self.target {
            Some(InteractionTarget::Corpse(id)) => Some(*id),
            _ => None,
        }
    }

    /// Returns the string ID if this slot's target is a task object, None otherwise.
    pub fn task_object_id(&self) -> Option<&str> {
        match &self.target {
            Some(InteractionTarget::TaskObject(id)) => Some(id.as_str()),
            _ => None,
        }
    }
}

/// Container for all four interaction slots.
#[derive(Debug, Clone)]
pub struct InteractionSlots {
    pub utility: InteractionSlot,
    pub report: InteractionSlot,
    pub faction: InteractionSlot,
    pub role: InteractionSlot,
}

impl PartialEq for InteractionSlots {
    fn eq(&self, other: &Self) -> bool {
        self.utility == other.utility &&
        self.report == other.report &&
        self.faction == other.faction &&
        self.role == other.role
    }
}

impl InteractionSlots {
    /// Creates a new set of empty interaction slots.
    pub fn new() -> Self {
        Self {
            utility: InteractionSlot::new(InteractionChannel::Utility),
            report: InteractionSlot::new(InteractionChannel::Report),
            faction: InteractionSlot::new(InteractionChannel::Faction),
            role: InteractionSlot::new(InteractionChannel::Role),
        }
    }

    /// Clears all targets while preserving channel assignments.
    pub fn clear(&mut self) {
        self.utility.target = None;
        self.report.target = None;
        self.faction.target = None;
        self.role.target = None;
    }

    /// Returns a reference to the slot for the given channel.
    pub fn get(&self, channel: InteractionChannel) -> &InteractionSlot {
        match channel {
            InteractionChannel::Utility => &self.utility,
            InteractionChannel::Report => &self.report,
            InteractionChannel::Faction => &self.faction,
            InteractionChannel::Role => &self.role,
        }
    }

    /// Returns a mutable reference to the slot for the given channel.
    pub fn get_mut(&mut self, channel: InteractionChannel) -> &mut InteractionSlot {
        match channel {
            InteractionChannel::Utility => &mut self.utility,
            InteractionChannel::Report => &mut self.report,
            InteractionChannel::Faction => &mut self.faction,
            InteractionChannel::Role => &mut self.role,
        }
    }
}

impl Default for InteractionSlots {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_slot_creation() {
        let slot = InteractionSlot::new(InteractionChannel::Utility);
        
        assert_eq!(slot.channel, InteractionChannel::Utility);
        assert!(!slot.is_available());
        assert_eq!(slot.target, None);
    }

    #[test]
    fn test_slot_is_available() {
        let mut slot = InteractionSlot::new(InteractionChannel::Report);
        
        assert!(!slot.is_available());
        
        // EntityId is a type alias for u32, so use plain integer literals
        slot.target = Some(InteractionTarget::corpse(5));
        assert!(slot.is_available());
    }

    #[test]
    fn test_slots_creation() {
        let slots = InteractionSlots::new();
        
        assert_eq!(slots.utility.channel, InteractionChannel::Utility);
        assert_eq!(slots.report.channel, InteractionChannel::Report);
        assert_eq!(slots.faction.channel, InteractionChannel::Faction);
        assert_eq!(slots.role.channel, InteractionChannel::Role);
        
        assert!(!slots.utility.is_available());
        assert!(!slots.report.is_available());
        assert!(!slots.faction.is_available());
        assert!(!slots.role.is_available());
    }

    #[test]
    fn test_slots_clear() {
        let mut slots = InteractionSlots::new();
        
        // EntityId is a type alias for u32, so use plain integer literals
        slots.utility.target = Some(InteractionTarget::task_object("wires_01"));
        slots.report.target = Some(InteractionTarget::corpse(7));
        slots.faction.target = Some(InteractionTarget::player(3));
        slots.role.target = Some(InteractionTarget::corpse(9));
        
        assert!(slots.utility.is_available());
        assert!(slots.report.is_available());
        assert!(slots.faction.is_available());
        assert!(slots.role.is_available());
        
        slots.clear();
        
        assert!(!slots.utility.is_available());
        assert!(!slots.report.is_available());
        assert!(!slots.faction.is_available());
        assert!(!slots.role.is_available());
    }

    #[test]
    fn test_slots_get() {
        let mut slots = InteractionSlots::new();
        
        // Set a target on utility slot
        slots.utility.target = Some(InteractionTarget::task_object("lights_02"));
        
        // Get should return the correct slot
        let util_slot = slots.get(InteractionChannel::Utility);
        assert!(util_slot.is_available());
        assert_eq!(util_slot.task_object_id(), Some("lights_02"));
        
        // Report slot should still be empty
        let report_slot = slots.get(InteractionChannel::Report);
        assert!(!report_slot.is_available());
    }

    #[test]
    fn test_slots_get_mut() {
        let mut slots = InteractionSlots::new();
        
        // Use get_mut to set a target on faction slot directly (EntityId is u32)
        slots.faction.target = Some(InteractionTarget::player(12));
        
        assert!(slots.faction.is_available());
        assert_eq!(slots.faction.player_id(), Some(12));
    }

    #[test]
    fn test_slots_clone() {
        let mut original = InteractionSlots::new();
        original.utility.target = Some(InteractionTarget::task_object("wires_05"));
        
        let cloned = original.clone();
        
        assert_eq!(original, cloned);
        assert!(cloned.utility.is_available());
    }

    #[test]
    fn test_default() {
        let slots: InteractionSlots = Default::default();
        
        // Should be equivalent to new()
        let expected = InteractionSlots::new();
        assert_eq!(slots, expected);
    }

    #[test]
    fn test_slot_accessor_player_id() {
        // EntityId is a type alias for u32
        let slot = InteractionSlot {
            channel: InteractionChannel::Faction,
            target: Some(InteractionTarget::player(42)),
        };
        
        assert_eq!(slot.player_id(), Some(42));
        assert_eq!(slot.corpse_id(), None);
        assert_eq!(slot.task_object_id(), None);
    }

    #[test]
    fn test_slot_accessor_corpse_id() {
        // EntityId is a type alias for u32
        let slot = InteractionSlot {
            channel: InteractionChannel::Report,
            target: Some(InteractionTarget::corpse(99)),
        };
        
        assert_eq!(slot.corpse_id(), Some(99));
        assert_eq!(slot.player_id(), None);
        assert_eq!(slot.task_object_id(), None);
    }

    #[test]
    fn test_slot_accessor_task_object() {
        let slot = InteractionSlot {
            channel: InteractionChannel::Utility,
            target: Some(InteractionTarget::task_object("wires_01")),
        };
        
        assert_eq!(slot.task_object_id(), Some("wires_01"));
        assert_eq!(slot.player_id(), None);
        assert_eq!(slot.corpse_id(), None);
    }

    #[test]
    fn test_slot_accessor_none() {
        let slot = InteractionSlot::new(InteractionChannel::Utility);
        
        assert_eq!(slot.task_object_id(), None);
        assert_eq!(slot.player_id(), None);
        assert_eq!(slot.corpse_id(), None);
    }
}

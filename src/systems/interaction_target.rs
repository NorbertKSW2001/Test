use crate::entities::id::EntityId;

/// Represents a target that can be interacted with in the game world.
/// 
/// This enum provides a unified representation for interaction targets:
/// - Players (identified by EntityId)
/// - Corpses (identified by EntityId)
/// - Task objects (map-defined JSON interactables identified by string IDs)
/// 
/// This is purely a target reference and does not perform any interactions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InteractionTarget {
    Player(EntityId),
    Corpse(EntityId),
    TaskObject(String),
}

impl InteractionTarget {
    /// Creates an interaction target for a player by their EntityId.
    pub fn player(id: EntityId) -> Self {
        Self::Player(id)
    }

    /// Creates an interaction target for a corpse by its EntityId.
    pub fn corpse(id: EntityId) -> Self {
        Self::Corpse(id)
    }

    /// Creates an interaction target for a task object (map-defined interactable).
    pub fn task_object(id: impl Into<String>) -> Self {
        Self::TaskObject(id.into())
    }

    /// Returns true if this target represents a player.
    pub fn is_player(&self) -> bool {
        matches!(self, Self::Player(_))
    }

    /// Returns true if this target represents a corpse.
    pub fn is_corpse(&self) -> bool {
        matches!(self, Self::Corpse(_))
    }

    /// Returns true if this target represents a task object.
    pub fn is_task_object(&self) -> bool {
        matches!(self, Self::TaskObject(_))
    }

    /// Returns the EntityId if this target is a player, None otherwise.
    pub fn player_id(&self) -> Option<EntityId> {
        match self {
            Self::Player(id) => Some(*id),
            _ => None,
        }
    }

    /// Returns the EntityId if this target is a corpse, None otherwise.
    pub fn corpse_id(&self) -> Option<EntityId> {
        match self {
            Self::Corpse(id) => Some(*id),
            _ => None,
        }
    }

    /// Returns the string ID if this target is a task object, None otherwise.
    pub fn task_object_id(&self) -> Option<&str> {
        match self {
            Self::TaskObject(id) => Some(id.as_str()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_player_target() {
        let target = InteractionTarget::player(5);
        
        assert!(target.is_player());
        assert!(!target.is_corpse());
        assert!(!target.is_task_object());
        assert_eq!(target.player_id(), Some(5));
        assert_eq!(target.corpse_id(), None);
        assert_eq!(target.task_object_id(), None);
    }

    #[test]
    fn test_corpse_target() {
        let target = InteractionTarget::corpse(8);
        
        assert!(!target.is_player());
        assert!(target.is_corpse());
        assert!(!target.is_task_object());
        assert_eq!(target.player_id(), None);
        assert_eq!(target.corpse_id(), Some(8));
        assert_eq!(target.task_object_id(), None);
    }

    #[test]
    fn test_task_object_target() {
        let target = InteractionTarget::task_object("wires_01");
        
        assert!(!target.is_player());
        assert!(!target.is_corpse());
        assert!(target.is_task_object());
        assert_eq!(target.player_id(), None);
        assert_eq!(target.corpse_id(), None);
        assert_eq!(target.task_object_id(), Some("wires_01"));
    }

    #[test]
    fn test_target_clone() {
        let target = InteractionTarget::player(42);
        let cloned = target.clone();
        
        assert_eq!(target, cloned);
        assert_eq!(cloned.player_id(), Some(42));
    }

    #[test]
    fn test_equality() {
        let player1 = InteractionTarget::player(7);
        let player2 = InteractionTarget::player(7);
        let player3 = InteractionTarget::player(9);
        
        assert_eq!(player1, player2);
        assert_ne!(player1, player3);

        let corpse1 = InteractionTarget::corpse(10);
        let corpse2 = InteractionTarget::corpse(10);
        
        assert_eq!(corpse1, corpse2);

        let task1 = InteractionTarget::task_object("lights_05");
        let task2 = InteractionTarget::task_object("lights_05");
        
        assert_eq!(task1, task2);
    }
}

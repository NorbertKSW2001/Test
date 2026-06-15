use crate::entities::id::EntityId;

/// The outcome of a vote resolution during a meeting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MeetingOutcome {
    /// No player was eliminated; votes were tied or everyone skipped.
    NoElimination,
    /// A specific player was voted out.
    Eliminated(EntityId),
}

// ================================================================
// Unit tests
// ================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_elimination_constructs_and_clones() {
        let outcome = MeetingOutcome::NoElimination;
        assert!(matches!(outcome, MeetingOutcome::NoElimination));

        let cloned = outcome.clone();
        assert_eq!(cloned, outcome);
    }

    #[test]
    fn eliminated_constructs_and_clones() {
        let id: EntityId = 42;
        let outcome = MeetingOutcome::Eliminated(id);
        assert!(matches!(outcome, MeetingOutcome::Eliminated(42)));

        let cloned = outcome.clone();
        assert_eq!(cloned, outcome);
    }

    #[test]
    fn no_elimination_not_equal_to_eliminated() {
        let no_elim = MeetingOutcome::NoElimination;
        let elim = MeetingOutcome::Eliminated(1);
        assert_ne!(no_elim, elim);
    }

    #[test]
    fn eliminated_with_different_ids_are_not_equal() {
        let a = MeetingOutcome::Eliminated(1);
        let b = MeetingOutcome::Eliminated(2);
        assert_ne!(a, b);
    }
}

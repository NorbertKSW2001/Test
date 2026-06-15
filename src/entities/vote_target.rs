use crate::entities::id::EntityId;

/// The target of a local player's vote during a meeting.
///
/// This is **UI selection state only** — it represents what the player
/// has clicked on, not a submitted or authoritative vote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoteTarget {
    /// Vote for a specific player by their EntityId.
    Player(EntityId),
    /// Skip the vote (abstain).
    Skip,
}

// ================================================================
// Unit tests
// ================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vote_target_is_copy() {
        // Compile-time check: Copy requires Clone.
        fn assert_copy<T: Copy>() {}
        assert_copy::<VoteTarget>();
    }

    #[test]
    fn player_and_skip_are_distinct() {
        let player_target = VoteTarget::Player(42);
        let skip_target = VoteTarget::Skip;
        assert_ne!(player_target, skip_target);
    }

    #[test]
    fn same_player_ids_equate() {
        let a = VoteTarget::Player(7);
        let b = VoteTarget::Player(7);
        assert_eq!(a, b);
    }

    #[test]
    fn different_player_ids_dont_equate() {
        let a = VoteTarget::Player(7);
        let b = VoteTarget::Player(99);
        assert_ne!(a, b);
    }
}

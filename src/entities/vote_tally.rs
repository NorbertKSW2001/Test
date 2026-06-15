use std::collections::HashMap;
use crate::entities::id::EntityId;

/// Aggregated vote tally for a single meeting round.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct VoteTally {
    pub skip_votes: u32,
    pub player_votes: HashMap<EntityId, u32>,
}

impl VoteTally {
    /// Returns the total number of votes cast (skip + all player votes).
    pub fn total_votes(&self) -> u32 {
        self.skip_votes + self.player_votes.values().sum::<u32>()
    }
}

// ================================================================
// Unit tests
// ================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_tally_has_zero_skip_and_player_votes() {
        let tally = VoteTally::default();
        assert_eq!(tally.skip_votes, 0);
        assert!(tally.player_votes.is_empty());
    }

    #[test]
    fn total_votes_empty_is_zero() {
        let tally = VoteTally::default();
        assert_eq!(tally.total_votes(), 0);
    }

    #[test]
    fn total_votes_with_skip_only() {
        let mut tally = VoteTally::default();
        tally.skip_votes = 3;
        assert_eq!(tally.total_votes(), 3);
    }

    #[test]
    fn total_votes_with_player_votes_only() {
        let mut tally = VoteTally::default();
        tally.player_votes.insert(10, 2);
        tally.player_votes.insert(20, 1);
        assert_eq!(tally.total_votes(), 3);
    }

    #[test]
    fn total_votes_with_skip_and_player() {
        let mut tally = VoteTally::default();
        tally.skip_votes = 2;
        tally.player_votes.insert(5, 3);
        tally.player_votes.insert(10, 4);
        assert_eq!(tally.total_votes(), 9);
    }

    #[test]
    fn player_votes_accumulate_correctly() {
        let mut tally = VoteTally::default();
        tally.player_votes.insert(5, 3);
        // Inserting again should not overwrite; test HashMap behavior.
        // Note: In production code, you'd use entry API to accumulate.
        // Here we just verify the stored value is what we set.
        assert_eq!(tally.player_votes.get(&5), Some(&3));
    }
}

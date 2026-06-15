use std::fmt;

use crate::entities::id::EntityId;
use crate::tasks::activity::ActivityLaunchSpec;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotAttemptResult {
    Success,
    NoTarget,
    PermissionDenied,
    InvalidTarget,
}

impl fmt::Display for SlotAttemptResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SlotAttemptResult::Success => write!(f, "SUCCESS"),
            SlotAttemptResult::NoTarget => write!(f, "FAILED (NoTarget)"),
            SlotAttemptResult::PermissionDenied => write!(f, "FAILED (PermissionDenied)"),
            SlotAttemptResult::InvalidTarget => write!(f, "FAILED (InvalidTarget)"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotActionResult {
    None,

    LaunchActivity {
        spec: ActivityLaunchSpec,
    },

    Reported {
        reporter_id: EntityId,
        corpse_id: EntityId,
    },

    Killed {
        killer_id: EntityId,
        victim_id: EntityId,
        corpse_id: EntityId,
    },
}
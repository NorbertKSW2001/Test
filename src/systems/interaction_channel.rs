/// Represents an interaction channel that can hold a target.
/// 
/// The game uses four stable channels:
/// - Utility: For task interactables (wires, lights, etc.)
/// - Report: For reporting corpses
/// - Faction: For faction-related interactions with players
/// - Role: For role-specific abilities and actions
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InteractionChannel {
    Utility,
    Report,
    Faction,
    Role,
}

impl InteractionChannel {
    /// Returns a human-readable display name for this channel.
    pub fn display_name(&self) -> &'static str {
        match self {
            InteractionChannel::Utility => "Utility",
            InteractionChannel::Report => "Report",
            InteractionChannel::Faction => "Faction",
            InteractionChannel::Role => "Role",
        }
    }
}

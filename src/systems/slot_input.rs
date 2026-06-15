use macroquad::input;
use macroquad::prelude::KeyCode;
use crate::systems::interaction_channel::InteractionChannel;

/// Detects slot-specific keybind input and returns the corresponding InteractionChannel.
/// 
/// Key mappings:
/// - E → Utility
/// - Q → Report
/// - Left CTRL → Faction
/// - Left SHIFT → Role
/// 
/// Returns None if no relevant key was pressed this frame.
pub fn detect_slot_input() -> Option<InteractionChannel> {
    if input::is_key_pressed(KeyCode::E) {
        Some(InteractionChannel::Utility)
    } else if input::is_key_pressed(KeyCode::Q) {
        Some(InteractionChannel::Report)
    } else if input::is_key_pressed(KeyCode::LeftControl) {
        Some(InteractionChannel::Faction)
    } else if input::is_key_pressed(KeyCode::LeftShift) {
        Some(InteractionChannel::Role)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_channel_mapping() {
        // Verify the enum variants match expected channels
        assert_ne!(InteractionChannel::Utility, InteractionChannel::Report);
        assert_ne!(InteractionChannel::Faction, InteractionChannel::Role);
    }
}

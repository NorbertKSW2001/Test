use crate::audio::events::{AudioCue, AudioEvent};
use crate::entities::entity_manager::EntityManager;
use crate::entities::id::EntityId;
use crate::entities::slot_result::SlotActionResult;
use crate::systems::interaction_channel::InteractionChannel;
use crate::systems::interaction_slot::InteractionSlots;
use crate::systems::kill_executor::{execute_kill, KillExecutionResult};
use crate::systems::task_launcher::TaskLauncher;
use crate::tasks::activity::ActivityLaunchSpec;

pub fn dispatch_slot_action(
    channel: InteractionChannel,
    slots: &InteractionSlots,
    local_player_id: EntityId,
    entity_manager: &mut EntityManager,
    audio_events: &mut Vec<AudioEvent>,
) -> SlotActionResult {
    match channel {
        InteractionChannel::Faction => {
            let Some(target) = &slots.faction.target else {
                return SlotActionResult::None;
            };

            if !target.is_player() {
                return SlotActionResult::None;
            }

            let Some(victim_id) = target.player_id() else {
                return SlotActionResult::None;
            };

            let victim_audio_position = entity_manager.get_player(victim_id).map(|victim| {
                (
                    victim.actor.x + victim.actor.size * 0.5,
                    victim.actor.y + victim.actor.size * 0.5,
                )
            });

            match execute_kill(local_player_id, victim_id, entity_manager) {
                KillExecutionResult::Killed {
                    killer_id,
                    victim_id,
                    corpse_id,
                } => {
                    println!("[KILL] Executed");

                    if let Some((x, y)) = victim_audio_position {
                        crate::audio::emit_spatial(audio_events, AudioCue::Beep, x, y);
                    }

                    SlotActionResult::Killed {
                        killer_id,
                        victim_id,
                        corpse_id,
                    }
                }
                KillExecutionResult::Rejected { reason } => {
                    println!("[KILL] Rejected: {}", reason);
                    SlotActionResult::None
                }
            }
        }

        InteractionChannel::Utility => {
            if let Some(local_player) = entity_manager.local_player(local_player_id) {
                if let Some((object_id, task_type)) = TaskLauncher::attempt_launch(
                    slots,
                    local_player,
                    &local_player.task_manager,
                ) {
                    println!("[ACTION] Task-list activity ready: {}", object_id);

                    return SlotActionResult::LaunchActivity {
                        spec: ActivityLaunchSpec::task_list_task(object_id, task_type),
                    };
                } else {
                    println!("[ACTION] Utility not available");
                }
            }

            SlotActionResult::None
        }

        InteractionChannel::Report => {
            let Some(target) = &slots.report.target else {
                return SlotActionResult::None;
            };

            if !target.is_corpse() {
                return SlotActionResult::None;
            }

            let Some(corpse_id) = target.corpse_id() else {
                return SlotActionResult::None;
            };

            println!(
                "[MEETING] Body reported by EntityId({}) on corpse EntityId({})",
                local_player_id,
                corpse_id
            );

            crate::audio::emit_global(audio_events, AudioCue::Beep);

            SlotActionResult::Reported {
                reporter_id: local_player_id,
                corpse_id,
            }
        }

        InteractionChannel::Role => {
            println!("[ACTION] Role not implemented");
            SlotActionResult::None
        }
    }
}
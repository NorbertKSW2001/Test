use crate::entities::role::RoleKind;
use crate::network::dto::{
    ActivityKindDto,
    HostRolePoolDto,
    InteractionChannelDto,
    RoleKindDto,
};
use crate::systems::interaction_channel::InteractionChannel;
use crate::systems::match_setup::{
    HostRolePool,
    MatchSetupConfig,
    RoleDebugOverride,
};
use crate::tasks::activity::ActivityKind;

pub(super) fn interaction_channel_from_dto(dto: InteractionChannelDto) -> InteractionChannel {
    match dto {
        InteractionChannelDto::Utility => InteractionChannel::Utility,
        InteractionChannelDto::Report => InteractionChannel::Report,
        InteractionChannelDto::Faction => InteractionChannel::Faction,
        InteractionChannelDto::Role => InteractionChannel::Role,
    }
}

pub(super) fn activity_kind_to_dto(kind: ActivityKind) -> ActivityKindDto {
    match kind {
        ActivityKind::TaskListTask => ActivityKindDto::TaskListTask,
        ActivityKind::RoleAction => ActivityKindDto::RoleAction,
        ActivityKind::WorldAction => ActivityKindDto::WorldAction,
    }
}

pub(super) fn activity_kind_from_dto(kind: ActivityKindDto) -> ActivityKind {
    match kind {
        ActivityKindDto::TaskListTask => ActivityKind::TaskListTask,
        ActivityKindDto::RoleAction => ActivityKind::RoleAction,
        ActivityKindDto::WorldAction => ActivityKind::WorldAction,
    }
}

pub(super) fn role_kind_from_dto(role_kind: RoleKindDto) -> RoleKind {
    match role_kind {
        RoleKindDto::Robot => RoleKind::Robot,
        RoleKindDto::Virus => RoleKind::Virus,
    }
}

pub(super) fn build_match_setup_config(host_role_pool: &HostRolePool) -> MatchSetupConfig {
    MatchSetupConfig {
        host_role_pool: host_role_pool.clone(),
        debug_override: RoleDebugOverride::None,
    }
}

pub(super) fn apply_host_role_pool_from_snapshot(
    host_role_pool: &mut HostRolePool,
    dto: &HostRolePoolDto,
) {
    host_role_pool.enabled_roles = dto
        .enabled_roles
        .iter()
        .copied()
        .map(role_kind_from_dto)
        .collect();
    host_role_pool.threat_count = dto.threat_count;
    host_role_pool.ensure_mvp_valid();
}

pub(super) fn sanitize_network_chat_text(text: &str) -> String {
    text.chars()
        .filter(|ch| matches!(*ch as u32, 0x20..=0x7E))
        .take(255)
        .collect::<String>()
        .trim()
        .to_string()
}
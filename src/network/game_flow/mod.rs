mod client_receive;
mod client_send;
mod heartbeat;
mod helpers;
mod host_receive;
mod lifecycle;
mod match_start;
mod meeting_chat;
mod pump;
mod snapshots;
mod state;
mod transport_start;
mod ui;
mod voice_flow;

pub use state::{ClientNetworkPumpOutcome, GameNetwork};
pub use ui::build_lobby_network_ui_info;

use client_send::send_lifecycle_ack;

use helpers::{
    activity_kind_from_dto,
    activity_kind_to_dto,
    apply_host_role_pool_from_snapshot,
    build_match_setup_config,
    interaction_channel_from_dto,
    role_kind_from_dto,
    sanitize_network_chat_text,
};

use lifecycle::{
    send_host_message_to_network_player,
    send_reliable_lifecycle_to_player,
};

use meeting_chat::meeting_chat_recipients_for_sender;

use state::{
    UdpHostClientRecord,
    LOBBY_SNAPSHOT_INTERVAL_SECONDS,
    MATCH_BODY_REPORTED_SNAPSHOT_HZ,
    MATCH_ENDGAME_SNAPSHOT_HZ,
    MATCH_MAP_ID,
    MATCH_MEETING_SNAPSHOT_HZ,
    MATCH_PLAYING_SNAPSHOT_HZ,
    MATCH_VERDICT_SNAPSHOT_HZ,
};

use voice_flow::route_and_forward_voice_packet;
use crate::network::runtime::NetworkRuntime;
use crate::screens::lobby::{
    LobbyNetworkPlayerUiRecord,
    LobbyNetworkUiInfo,
};

pub fn build_lobby_network_ui_info(network_runtime: &NetworkRuntime) -> LobbyNetworkUiInfo {
    match network_runtime {
        NetworkRuntime::Offline(runtime) => LobbyNetworkUiInfo {
            mode_label: "Offline".to_string(),
            room_code: None,
            local_network_player_id: Some(runtime.local_player_id.value()),
            connected_players: vec![LobbyNetworkPlayerUiRecord {
                player_id: runtime.local_player_id.value(),
                display_name: "Local Player".to_string(),
                is_host: true,
            }],
            connection_status: Some("Offline/local simulation".to_string()),
        },
        NetworkRuntime::Host(runtime) => LobbyNetworkUiInfo {
            mode_label: "Host".to_string(),
            room_code: runtime
                .room_code
                .as_ref()
                .map(|code| code.as_str().to_string()),
            local_network_player_id: Some(runtime.local_host_player_id.value()),
            connected_players: runtime
                .connected_players
                .iter()
                .map(|player| LobbyNetworkPlayerUiRecord {
                    player_id: player.player_id.value(),
                    display_name: player.display_name.clone(),
                    is_host: player.is_host,
                })
                .collect(),
            connection_status: Some(format!(
                "UDP host active. Connected network players: {}",
                runtime.player_count()
            )),
        },
        NetworkRuntime::Client(runtime) => LobbyNetworkUiInfo {
            mode_label: "Client".to_string(),
            room_code: runtime
                .room_code
                .as_ref()
                .map(|code| code.as_str().to_string()),
            local_network_player_id: runtime.local_player_id.map(|id| id.value()),
            connected_players: runtime
                .local_player_id
                .map(|id| {
                    vec![LobbyNetworkPlayerUiRecord {
                        player_id: id.value(),
                        display_name: format!("You / Player {}", id.value()),
                        is_host: false,
                    }]
                })
                .unwrap_or_default(),
            connection_status: Some(format!(
                "Client connection state: {:?}",
                runtime.connection_state
            )),
        },
    }
}
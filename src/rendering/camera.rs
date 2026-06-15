use macroquad::prelude::*;
use crate::entities::entity_manager::EntityManager;
use crate::entities::id::EntityId;
use crate::map::loader::MapData;

/// Setup camera to follow the local player via EntityManager.
pub fn setup_camera(
    entity_manager: &EntityManager,
    local_player_id: EntityId,
    map_data: &MapData,
) {
    let player = entity_manager
        .local_player(local_player_id)
        .expect("Local player must exist");

    let player_center_x = (player.x + player.size * 0.5) * map_data.tile_size;
    let player_center_y = (player.y + player.size * 0.5) * map_data.tile_size;

    let visible_tiles_x = 25.0;
    let visible_width = visible_tiles_x * map_data.tile_size;
    let aspect_ratio = screen_height() / screen_width();
    let visible_height = visible_width * aspect_ratio;

    let camera = Camera2D {
        target: vec2(player_center_x, player_center_y),
        zoom: vec2(2.0 / visible_width, -2.0 / visible_height),
        ..Default::default()
    };

    set_camera(&camera);
}
use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct MapData {
    pub name: String,
    pub tile_size: f32,
    pub width: f32,
    pub height: f32,
    pub spawn_room: String,
    pub rooms: Vec<Room>,
    pub corridors: Vec<Corridor>,
    pub doorways: Vec<Doorway>,
    pub objects: Vec<Object>,
    pub interactables: Vec<Interactable>,

    /// Optional named spawn points defined by the map.
    ///
    /// These are centre-point coordinates in world/grid units, not actor top-left
    /// coordinates. Spawning code should convert them to actor top-left positions
    /// by subtracting half the actor size.
    ///
    /// #[serde(default)] keeps older maps compatible while we migrate.
    #[serde(default)]
    pub spawn_points: Vec<SpawnPoint>,
}

#[derive(Debug, Deserialize)]
pub struct Room {
    pub name: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Deserialize)]
pub struct Corridor {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Deserialize)]
pub struct Doorway {
    pub room: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Deserialize)]
pub struct Object {
    #[serde(rename = "type")]
    pub obj_type: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,

    #[serde(default)]
    pub blocks_vision: bool,
}

#[derive(Debug, Deserialize)]
pub struct Interactable {
    #[serde(rename = "type")]
    pub int_type: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,

    #[serde(default)]
    pub active: bool,

    pub id: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SpawnPoint {
    pub id: String,
    pub room: String,

    /// Spawn group.
    ///
    /// For now this will normally be "match".
    /// Later we can also use values like "lobby", "meeting", or map-specific
    /// groups without changing the schema again.
    #[serde(default = "default_spawn_group")]
    pub group: String,

    /// Centre-point x coordinate in world/grid units.
    pub x: f32,

    /// Centre-point y coordinate in world/grid units.
    pub y: f32,
}

fn default_spawn_group() -> String {
    "match".to_string()
}
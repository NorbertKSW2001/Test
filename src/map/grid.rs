use crate::map::loader::MapData;

#[derive(Debug)]
pub struct GameGrid {
    pub width: usize,
    pub height: usize,
    pub walkable: Vec<bool>,
    pub opaque: Vec<bool>,
}

impl GameGrid {
    pub fn new(map_data: &MapData) -> Self {
        let width = map_data.width as usize;
        let height = map_data.height as usize;
        
        // Everything starts as a Wall (not walkable, is opaque)
        let mut walkable = vec![false; width * height];
        let mut opaque = vec![true; width * height];

        // Helper to update grid layers
        let mut set_tile = |x: f32, y: f32, w: f32, h: f32, walk: bool, opaq: bool| {
            for cy in (y as usize)..((y + h) as usize) {
                for cx in (x as usize)..((x + w) as usize) {
                    if cx < width && cy < height {
                        walkable[cy * width + cx] = walk;
                        opaque[cy * width + cx] = opaq;
                    }
                }
            }
        };

        // 1. Carve Floors (Walkable, Transparent)
        for room in &map_data.rooms { set_tile(room.x, room.y, room.width, room.height, true, false); }
        for corr in &map_data.corridors { set_tile(corr.x, corr.y, corr.width, corr.height, true, false); }
        for door in &map_data.doorways { set_tile(door.x, door.y, door.width, door.height, true, false); }

        // 2. Stamp Objects (Non-walkable, based on blocks_vision)
        for obj in &map_data.objects {
            set_tile(obj.x, obj.y, obj.width, obj.height, false, obj.blocks_vision);
        }

        Self { width, height, walkable, opaque }
    }

    pub fn is_walkable(&self, x: usize, y: usize) -> bool {
        if x >= self.width || y >= self.height { return false; }
        self.walkable[y * self.width + x]
    }

    pub fn is_opaque(&self, x: usize, y: usize) -> bool {
        if x >= self.width || y >= self.height { return true; } // Out of bounds blocks light
        self.opaque[y * self.width + x]
    }
}
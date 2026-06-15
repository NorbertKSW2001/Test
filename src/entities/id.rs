pub type EntityId = u32;

#[derive(Debug, Default)]
pub struct EntityIdGenerator {
    next_id: EntityId,
}

impl EntityIdGenerator {
    pub fn new() -> Self {
        Self {
            next_id: 1,
        }
    }

    pub fn generate(&mut self) -> EntityId {
        let id = self.next_id;
        self.next_id += 1;
        id
    }
}

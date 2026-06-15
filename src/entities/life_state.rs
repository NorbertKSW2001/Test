#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LifeState {
    #[default]
    Alive,
    Dead,
    Ghost,
}

impl LifeState {
    pub fn is_alive(&self) -> bool {
        matches!(self, LifeState::Alive)
    }

    pub fn is_dead(&self) -> bool {
        matches!(self, LifeState::Dead)
    }

    pub fn is_ghost(&self) -> bool {
        matches!(self, LifeState::Ghost)
    }

    pub fn can_be_killed(&self) -> bool {
        matches!(self, LifeState::Alive)
    }

}


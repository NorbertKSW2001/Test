use super::action::ActionKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Faction {
    Robot,
    Threat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoleKind {
    Robot,
    Virus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Role {
    pub kind: RoleKind,
    pub faction: Faction,
}

impl Role {
    pub fn from_kind(kind: RoleKind) -> Self {
        Self {
            kind,
            faction: kind.default_faction(),
        }
    }

    pub fn robot() -> Self {
        Self::from_kind(RoleKind::Robot)
    }

    pub fn virus() -> Self {
        Self::from_kind(RoleKind::Virus)
    }

    pub fn contributes_to_task_victory(&self) -> bool {
        self.faction == Faction::Robot
    }
}

impl RoleKind {
    pub fn default_faction(&self) -> Faction {
        match self {
            RoleKind::Robot => Faction::Robot,
            RoleKind::Virus => Faction::Threat,
        }
    }

    pub fn actions(&self) -> &'static [ActionKind] {
        match self {
            RoleKind::Robot => ROBOT_ACTIONS,
            RoleKind::Virus => VIRUS_ACTIONS,
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            RoleKind::Robot => "Robot",
            RoleKind::Virus => "Virus",
        }
    }
}

const ROBOT_ACTIONS: &[ActionKind] = &[
    ActionKind::ReportCorpse,
];

const VIRUS_ACTIONS: &[ActionKind] = &[
    ActionKind::Kill,
    ActionKind::ReportCorpse,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn robot_role_maps_to_robot_faction() {
        let role = Role::robot();

        assert_eq!(role.kind, RoleKind::Robot);
        assert_eq!(role.faction, Faction::Robot);
    }

    #[test]
    fn virus_role_maps_to_threat_faction() {
        let role = Role::virus();

        assert_eq!(role.kind, RoleKind::Virus);
        assert_eq!(role.faction, Faction::Threat);
    }

    #[test]
    fn robot_can_report_but_not_kill() {
        let actions = RoleKind::Robot.actions();

        assert!(actions.contains(&ActionKind::ReportCorpse));
        assert!(!actions.contains(&ActionKind::Kill));
    }

    #[test]
    fn virus_can_kill_and_report() {
        let actions = RoleKind::Virus.actions();

        assert!(actions.contains(&ActionKind::Kill));
        assert!(actions.contains(&ActionKind::ReportCorpse));
    }

    #[test]
    fn only_robot_contributes_to_task_victory() {
        assert!(Role::robot().contributes_to_task_victory());
        assert!(!Role::virus().contributes_to_task_victory());
    }
}
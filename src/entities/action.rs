/// Represents a type of action that roles can perform.
/// 
/// This enum defines the capability model for role-based interactions.
/// The existence of an ActionKind variant does NOT imply that the action is implemented,
/// only that it can be represented as a permission/capability.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionKind {
    Kill,
    Scan,
    EatCorpse,
    ReportCorpse,
}

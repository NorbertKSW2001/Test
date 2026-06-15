use crate::entities::corpse::Corpse;
use crate::entities::id::EntityId;
use crate::entities::id::EntityIdGenerator;
use crate::entities::player::Player;
use crate::entities::role::Role;

/// Central owner of all world entities.
///
/// Responsibilities:
/// - Own all players
/// - Own all corpses
/// - Provide lookup helpers
/// - Provide spawn/despawn helpers
///
/// Non-responsibilities:
/// - Kill logic
/// - Meeting logic
/// - Networking
/// - Task systems
/// - Win conditions
#[derive(Debug, Default)]
pub struct EntityManager {
    pub id_generator: EntityIdGenerator,
    pub players: Vec<Player>,
    pub corpses: Vec<Corpse>,
}

impl EntityManager {
    /// Create an empty entity manager.
    pub fn new() -> Self {
        Self {
            id_generator: EntityIdGenerator::new(),
            players: Vec::new(),
            corpses: Vec::new(),
        }
    }

    // =========================================================
    // PLAYER MANAGEMENT
    // =========================================================

    /// Spawn a new player at (x, y) with the given role.
    ///
    /// Generates a unique EntityId via `self.id_generator.generate()`,
    /// creates the Player entity, inserts it into `self.players`,
    /// and returns the generated `EntityId`.
    pub fn spawn_player(
        &mut self,
        x: f32,
        y: f32,
        role: Role,
    ) -> EntityId {
        let id = self.id_generator.generate();
        let player = Player::with_role(id, x, y, role);
        self.players.push(player);
        id
    }

    /// Add a player to the world.
    pub fn add_player(&mut self, player: Player) {
        self.players.push(player);
    }

    /// Immutable lookup by entity id.
    pub fn get_player(&self, entity_id: EntityId) -> Option<&Player> {
        self.players
            .iter()
            .find(|player| player.entity_id == entity_id)
    }

    /// Mutable lookup by entity id.
    pub fn get_player_mut(
        &mut self,
        entity_id: EntityId,
    ) -> Option<&mut Player> {
        self.players
            .iter_mut()
            .find(|player| player.entity_id == entity_id)
    }

    /// Convenience accessor for the local (controlled) player.
    pub fn local_player(
        &self,
        local_player_id: EntityId,
    ) -> Option<&Player> {
        self.get_player(local_player_id)
    }

    /// Mutable convenience accessor for the local (controlled) player.
    pub fn local_player_mut(
        &mut self,
        local_player_id: EntityId,
    ) -> Option<&mut Player> {
        self.get_player_mut(local_player_id)
    }

    /// Remove a player entirely.
    ///
    /// This should rarely be used during gameplay,
    /// but may be useful for disconnects or cleanup.
    pub fn remove_player(
        &mut self,
        entity_id: EntityId,
    ) -> Option<Player> {
        let index = self
            .players
            .iter()
            .position(|player| player.entity_id == entity_id)?;

        Some(self.players.remove(index))
    }

    // =========================================================
    // CORPSE MANAGEMENT
    // =========================================================

    /// Spawn a corpse at the given position for the specified victim.
    ///
    /// Creates a new Corpse entity at (x, y) owned by victim_id.
    /// The corpse receives its own globally unique entity ID via the id_generator.
    ///
    /// Returns the generated corpse EntityId so authoritative systems can register
    /// a matching NetworkEntityId.
    pub fn spawn_corpse(&mut self, victim_id: EntityId, x: f32, y: f32) -> EntityId {
        let corpse_id = self.id_generator.generate();

        let corpse = Corpse::new(
            corpse_id,
            victim_id,
            x,
            y,
        );

        self.corpses.push(corpse);

        corpse_id
    }

    /// Add a corpse to the world.
    pub fn add_corpse(&mut self, corpse: Corpse) {
        self.corpses.push(corpse);
    }

    /// Immutable corpse lookup.
    pub fn get_corpse(
        &self,
        entity_id: EntityId,
    ) -> Option<&Corpse> {
        self.corpses
            .iter()
            .find(|corpse| corpse.actor.entity_id == entity_id)
    }

    /// Mutable corpse lookup.
    pub fn get_corpse_mut(
        &mut self,
        entity_id: EntityId,
    ) -> Option<&mut Corpse> {
        self.corpses
            .iter_mut()
            .find(|corpse| corpse.actor.entity_id == entity_id)
    }

    /// Remove a corpse from the world.
    ///
    /// Used later for:
    /// - Cannibal
    /// - Scrapper
    /// - Meeting cleanup
    pub fn remove_corpse(
        &mut self,
        entity_id: EntityId,
    ) -> Option<Corpse> {
        let index = self
            .corpses
            .iter()
            .position(|corpse| corpse.actor.entity_id == entity_id)?;

        Some(self.corpses.remove(index))
    }

    // =========================================================
    // GENERIC LOOKUPS
    // =========================================================

    /// Returns true if any player exists with this id.
    pub fn player_exists(
        &self,
        entity_id: EntityId,
    ) -> bool {
        self.get_player(entity_id).is_some()
    }

    /// Returns true if any corpse exists with this id.
    pub fn corpse_exists(
        &self,
        entity_id: EntityId,
    ) -> bool {
        self.get_corpse(entity_id).is_some()
    }

    /// Find a corpse belonging to a specific player.
    ///
    /// Useful for:
    /// - reporting systems
    /// - victim lookups
    /// - spectator tools
    pub fn corpse_for_player(
        &self,
        player_id: EntityId,
    ) -> Option<&Corpse> {
        self.corpses
            .iter()
            .find(|corpse| corpse.owner_player_id == player_id)
    }

    /// Mutable version of corpse_for_player.
    pub fn corpse_for_player_mut(
        &mut self,
        player_id: EntityId,
    ) -> Option<&mut Corpse> {
        self.corpses
            .iter_mut()
            .find(|corpse| corpse.owner_player_id == player_id)
    }

    // =========================================================
    // RENDERING HELPERS
    // =========================================================

    /// Draw all corpses.
    ///
    /// Players are still rendered through the existing
    /// player rendering path for now.
    pub fn draw_corpses(&self, tile_size: f32) {
        for corpse in &self.corpses {
            corpse.draw(tile_size);
        }
    }

    /// Get an iterator over all corpses.
    pub fn corpses(&self) -> impl Iterator<Item = &Corpse> + '_ {
        self.corpses.iter()
    }

    /// Get an iterator over all players.
    pub fn players(&self) -> impl Iterator<Item = &Player> + '_ {
        self.players.iter()
    }
}

// =========================================================
// TESTS
// =========================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spawn_player_generates_unique_ids() {
        let mut em = EntityManager::new();

        let id1 = em.spawn_player(1.0, 1.0, Role::virus());
        let id2 = em.spawn_player(2.0, 2.0, Role::robot());

        assert_ne!(id1, id2);
    }

    #[test]
    fn corpse_ids_differ_from_owner_ids() {
        let mut em = EntityManager::new();

        let victim_id = em.spawn_player(1.0, 1.0, Role::virus());
        let corpse_id = em.spawn_corpse(victim_id, 3.0, 3.0);

        let corpse = em
            .corpse_for_player(victim_id)
            .expect("corpse should exist");

        assert_eq!(corpse.actor.entity_id, corpse_id);
        assert_ne!(corpse.actor.entity_id, victim_id);
    }

    #[test]
    fn spawn_player_returns_generated_id() {
        let mut em = EntityManager::new();

        let expected_id = 1u32;
        let actual_id = em.spawn_player(5.0, 5.0, Role::virus());

        assert_eq!(actual_id, expected_id);
    }

    #[test]
    fn spawn_player_inserts_into_players() {
        let mut em = EntityManager::new();

        let id = em.spawn_player(10.0, 10.0, Role::robot());

        assert!(em.player_exists(id));

        let player = em.get_player(id).expect("player should exist");

        assert_eq!(player.x, 10.0);
        assert_eq!(player.y, 10.0);
    }
}
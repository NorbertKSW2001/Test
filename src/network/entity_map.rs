use std::collections::HashMap;

use crate::entities::id::EntityId;
use crate::network::ids::{NetworkEntityId, NetworkPlayerId};

#[derive(Debug, Clone, Default)]
pub struct NetworkEntityMap {
    network_entity_to_local_entity: HashMap<NetworkEntityId, EntityId>,
    local_entity_to_network_entity: HashMap<EntityId, NetworkEntityId>,

    network_player_to_local_entity: HashMap<NetworkPlayerId, EntityId>,
    local_entity_to_network_player: HashMap<EntityId, NetworkPlayerId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkEntityMapError {
    NetworkEntityAlreadyMapped {
        network_entity_id: NetworkEntityId,
        existing_local_entity_id: EntityId,
    },
    LocalEntityAlreadyMappedToNetworkEntity {
        local_entity_id: EntityId,
        existing_network_entity_id: NetworkEntityId,
    },
    NetworkPlayerAlreadyMapped {
        network_player_id: NetworkPlayerId,
        existing_local_entity_id: EntityId,
    },
    LocalEntityAlreadyMappedToNetworkPlayer {
        local_entity_id: EntityId,
        existing_network_player_id: NetworkPlayerId,
    },
    PlayerEntityWithoutEntityMapping {
        network_player_id: NetworkPlayerId,
        network_entity_id: NetworkEntityId,
        local_entity_id: EntityId,
    },
}

impl NetworkEntityMap {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.network_entity_to_local_entity.clear();
        self.local_entity_to_network_entity.clear();
        self.network_player_to_local_entity.clear();
        self.local_entity_to_network_player.clear();
    }

    pub fn register_entity(
        &mut self,
        network_entity_id: NetworkEntityId,
        local_entity_id: EntityId,
    ) -> Result<(), NetworkEntityMapError> {
        if let Some(existing_local_entity_id) =
            self.network_entity_to_local_entity.get(&network_entity_id)
        {
            if *existing_local_entity_id != local_entity_id {
                return Err(NetworkEntityMapError::NetworkEntityAlreadyMapped {
                    network_entity_id,
                    existing_local_entity_id: *existing_local_entity_id,
                });
            }
        }

        if let Some(existing_network_entity_id) =
            self.local_entity_to_network_entity.get(&local_entity_id)
        {
            if *existing_network_entity_id != network_entity_id {
                return Err(
                    NetworkEntityMapError::LocalEntityAlreadyMappedToNetworkEntity {
                        local_entity_id,
                        existing_network_entity_id: *existing_network_entity_id,
                    },
                );
            }
        }

        self.network_entity_to_local_entity
            .insert(network_entity_id, local_entity_id);
        self.local_entity_to_network_entity
            .insert(local_entity_id, network_entity_id);

        Ok(())
    }

    pub fn register_player_entity(
        &mut self,
        network_player_id: NetworkPlayerId,
        network_entity_id: NetworkEntityId,
        local_entity_id: EntityId,
    ) -> Result<(), NetworkEntityMapError> {
        self.register_entity(network_entity_id, local_entity_id)?;

        if let Some(existing_local_entity_id) =
            self.network_player_to_local_entity.get(&network_player_id)
        {
            if *existing_local_entity_id != local_entity_id {
                return Err(NetworkEntityMapError::NetworkPlayerAlreadyMapped {
                    network_player_id,
                    existing_local_entity_id: *existing_local_entity_id,
                });
            }
        }

        if let Some(existing_network_player_id) =
            self.local_entity_to_network_player.get(&local_entity_id)
        {
            if *existing_network_player_id != network_player_id {
                return Err(
                    NetworkEntityMapError::LocalEntityAlreadyMappedToNetworkPlayer {
                        local_entity_id,
                        existing_network_player_id: *existing_network_player_id,
                    },
                );
            }
        }

        let mapped_local_entity_id =
            self.local_entity_for_network_entity(network_entity_id);

        if mapped_local_entity_id != Some(local_entity_id) {
            return Err(NetworkEntityMapError::PlayerEntityWithoutEntityMapping {
                network_player_id,
                network_entity_id,
                local_entity_id,
            });
        }

        self.network_player_to_local_entity
            .insert(network_player_id, local_entity_id);
        self.local_entity_to_network_player
            .insert(local_entity_id, network_player_id);

        Ok(())
    }

    pub fn unregister_entity_by_network_id(
        &mut self,
        network_entity_id: NetworkEntityId,
    ) -> Option<EntityId> {
        let local_entity_id = self
            .network_entity_to_local_entity
            .remove(&network_entity_id)?;

        self.local_entity_to_network_entity.remove(&local_entity_id);

        if let Some(network_player_id) =
            self.local_entity_to_network_player.remove(&local_entity_id)
        {
            self.network_player_to_local_entity
                .remove(&network_player_id);
        }

        Some(local_entity_id)
    }

    pub fn unregister_entity_by_local_id(
        &mut self,
        local_entity_id: EntityId,
    ) -> Option<NetworkEntityId> {
        let network_entity_id = self
            .local_entity_to_network_entity
            .remove(&local_entity_id)?;

        self.network_entity_to_local_entity
            .remove(&network_entity_id);

        if let Some(network_player_id) =
            self.local_entity_to_network_player.remove(&local_entity_id)
        {
            self.network_player_to_local_entity
                .remove(&network_player_id);
        }

        Some(network_entity_id)
    }

    pub fn local_entity_for_network_entity(
        &self,
        network_entity_id: NetworkEntityId,
    ) -> Option<EntityId> {
        self.network_entity_to_local_entity
            .get(&network_entity_id)
            .copied()
    }

    pub fn network_entity_for_local_entity(
        &self,
        local_entity_id: EntityId,
    ) -> Option<NetworkEntityId> {
        self.local_entity_to_network_entity
            .get(&local_entity_id)
            .copied()
    }

    pub fn local_entity_for_network_player(
        &self,
        network_player_id: NetworkPlayerId,
    ) -> Option<EntityId> {
        self.network_player_to_local_entity
            .get(&network_player_id)
            .copied()
    }

    pub fn network_player_for_local_entity(
        &self,
        local_entity_id: EntityId,
    ) -> Option<NetworkPlayerId> {
        self.local_entity_to_network_player
            .get(&local_entity_id)
            .copied()
    }

    pub fn network_entity_for_network_player(
        &self,
        network_player_id: NetworkPlayerId,
    ) -> Option<NetworkEntityId> {
        let local_entity_id = self.local_entity_for_network_player(network_player_id)?;
        self.network_entity_for_local_entity(local_entity_id)
    }

    pub fn network_player_for_network_entity(
        &self,
        network_entity_id: NetworkEntityId,
    ) -> Option<NetworkPlayerId> {
        let local_entity_id = self.local_entity_for_network_entity(network_entity_id)?;
        self.network_player_for_local_entity(local_entity_id)
    }

    pub fn contains_network_entity(
        &self,
        network_entity_id: NetworkEntityId,
    ) -> bool {
        self.network_entity_to_local_entity
            .contains_key(&network_entity_id)
    }

    pub fn contains_local_entity(
        &self,
        local_entity_id: EntityId,
    ) -> bool {
        self.local_entity_to_network_entity
            .contains_key(&local_entity_id)
    }

    pub fn contains_network_player(
        &self,
        network_player_id: NetworkPlayerId,
    ) -> bool {
        self.network_player_to_local_entity
            .contains_key(&network_player_id)
    }

    pub fn entity_mapping_count(&self) -> usize {
        self.network_entity_to_local_entity.len()
    }

    pub fn player_mapping_count(&self) -> usize {
        self.network_player_to_local_entity.len()
    }

    pub fn is_empty(&self) -> bool {
        self.network_entity_to_local_entity.is_empty()
            && self.local_entity_to_network_entity.is_empty()
            && self.network_player_to_local_entity.is_empty()
            && self.local_entity_to_network_player.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_entity_creates_bidirectional_mapping() {
        let mut map = NetworkEntityMap::new();

        let network_entity_id = NetworkEntityId::new(100);
        let local_entity_id: EntityId = 1;

        map.register_entity(network_entity_id, local_entity_id)
            .expect("entity registration should succeed");

        assert_eq!(
            map.local_entity_for_network_entity(network_entity_id),
            Some(local_entity_id)
        );
        assert_eq!(
            map.network_entity_for_local_entity(local_entity_id),
            Some(network_entity_id)
        );
    }

    #[test]
    fn register_same_entity_mapping_twice_is_idempotent() {
        let mut map = NetworkEntityMap::new();

        let network_entity_id = NetworkEntityId::new(100);
        let local_entity_id: EntityId = 1;

        map.register_entity(network_entity_id, local_entity_id)
            .expect("first registration should succeed");

        map.register_entity(network_entity_id, local_entity_id)
            .expect("same registration should be idempotent");

        assert_eq!(map.entity_mapping_count(), 1);
    }

    #[test]
    fn register_entity_rejects_conflicting_network_entity_mapping() {
        let mut map = NetworkEntityMap::new();

        let network_entity_id = NetworkEntityId::new(100);

        map.register_entity(network_entity_id, 1)
            .expect("first registration should succeed");

        let error = map
            .register_entity(network_entity_id, 2)
            .expect_err("conflicting network entity should be rejected");

        assert_eq!(
            error,
            NetworkEntityMapError::NetworkEntityAlreadyMapped {
                network_entity_id,
                existing_local_entity_id: 1,
            }
        );
    }

    #[test]
    fn register_entity_rejects_conflicting_local_entity_mapping() {
        let mut map = NetworkEntityMap::new();

        let local_entity_id: EntityId = 1;

        map.register_entity(NetworkEntityId::new(100), local_entity_id)
            .expect("first registration should succeed");

        let error = map
            .register_entity(NetworkEntityId::new(200), local_entity_id)
            .expect_err("conflicting local entity should be rejected");

        assert_eq!(
            error,
            NetworkEntityMapError::LocalEntityAlreadyMappedToNetworkEntity {
                local_entity_id,
                existing_network_entity_id: NetworkEntityId::new(100),
            }
        );
    }

    #[test]
    fn register_player_entity_creates_player_and_entity_mappings() {
        let mut map = NetworkEntityMap::new();

        let network_player_id = NetworkPlayerId::new(10);
        let network_entity_id = NetworkEntityId::new(100);
        let local_entity_id: EntityId = 1;

        map.register_player_entity(
            network_player_id,
            network_entity_id,
            local_entity_id,
        )
        .expect("player entity registration should succeed");

        assert_eq!(
            map.local_entity_for_network_player(network_player_id),
            Some(local_entity_id)
        );
        assert_eq!(
            map.network_player_for_local_entity(local_entity_id),
            Some(network_player_id)
        );
        assert_eq!(
            map.local_entity_for_network_entity(network_entity_id),
            Some(local_entity_id)
        );
        assert_eq!(
            map.network_entity_for_local_entity(local_entity_id),
            Some(network_entity_id)
        );
    }

    #[test]
    fn register_same_player_entity_twice_is_idempotent() {
        let mut map = NetworkEntityMap::new();

        let network_player_id = NetworkPlayerId::new(10);
        let network_entity_id = NetworkEntityId::new(100);
        let local_entity_id: EntityId = 1;

        map.register_player_entity(
            network_player_id,
            network_entity_id,
            local_entity_id,
        )
        .expect("first registration should succeed");

        map.register_player_entity(
            network_player_id,
            network_entity_id,
            local_entity_id,
        )
        .expect("same registration should be idempotent");

        assert_eq!(map.entity_mapping_count(), 1);
        assert_eq!(map.player_mapping_count(), 1);
    }

    #[test]
    fn unregister_by_network_entity_removes_entity_and_player_mappings() {
        let mut map = NetworkEntityMap::new();

        let network_player_id = NetworkPlayerId::new(10);
        let network_entity_id = NetworkEntityId::new(100);
        let local_entity_id: EntityId = 1;

        map.register_player_entity(
            network_player_id,
            network_entity_id,
            local_entity_id,
        )
        .expect("registration should succeed");

        let removed = map.unregister_entity_by_network_id(network_entity_id);

        assert_eq!(removed, Some(local_entity_id));
        assert_eq!(
            map.local_entity_for_network_entity(network_entity_id),
            None
        );
        assert_eq!(
            map.network_entity_for_local_entity(local_entity_id),
            None
        );
        assert_eq!(
            map.local_entity_for_network_player(network_player_id),
            None
        );
        assert_eq!(
            map.network_player_for_local_entity(local_entity_id),
            None
        );
    }

    #[test]
    fn unregister_by_local_entity_removes_entity_and_player_mappings() {
        let mut map = NetworkEntityMap::new();

        let network_player_id = NetworkPlayerId::new(10);
        let network_entity_id = NetworkEntityId::new(100);
        let local_entity_id: EntityId = 1;

        map.register_player_entity(
            network_player_id,
            network_entity_id,
            local_entity_id,
        )
        .expect("registration should succeed");

        let removed = map.unregister_entity_by_local_id(local_entity_id);

        assert_eq!(removed, Some(network_entity_id));
        assert_eq!(
            map.local_entity_for_network_entity(network_entity_id),
            None
        );
        assert_eq!(
            map.network_entity_for_local_entity(local_entity_id),
            None
        );
        assert_eq!(
            map.local_entity_for_network_player(network_player_id),
            None
        );
        assert_eq!(
            map.network_player_for_local_entity(local_entity_id),
            None
        );
    }

    #[test]
    fn clear_removes_all_mappings() {
        let mut map = NetworkEntityMap::new();

        map.register_player_entity(
            NetworkPlayerId::new(10),
            NetworkEntityId::new(100),
            1,
        )
        .expect("registration should succeed");

        map.register_entity(NetworkEntityId::new(200), 2)
            .expect("corpse/non-player entity registration should succeed");

        map.clear();

        assert!(map.is_empty());
        assert_eq!(map.entity_mapping_count(), 0);
        assert_eq!(map.player_mapping_count(), 0);
    }
}
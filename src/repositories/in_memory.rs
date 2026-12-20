use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use tokio::sync::RwLock;

use crate::error::RepoError;
use crate::models::{Duenio, Mascota};
use crate::repositories::sequence::{compute_block, SequenceBlock};
use crate::repositories::{ClinicRepository, SaveOutcome};

#[derive(Debug)]
struct Store {
    duenios: BTreeMap<i64, Duenio>,
    mascotas: BTreeMap<i64, StoredMascota>,
    duenio_next_val: i64,
    duenio_block: Option<SequenceBlock>,
    mascota_next_val: i64,
    mascota_block: Option<SequenceBlock>,
}

#[derive(Debug, Clone)]
struct StoredMascota {
    id: i64,
    nombre: Option<String>,
    especie: Option<String>,
    raza: Option<String>,
    color: Option<String>,
    id_duenio: Option<i64>,
}

impl Default for Store {
    fn default() -> Self {
        Self {
            duenios: BTreeMap::new(),
            mascotas: BTreeMap::new(),
            duenio_next_val: 1,
            duenio_block: None,
            mascota_next_val: 1,
            mascota_block: None,
        }
    }
}

impl Store {
    fn next_duenio_id(&mut self) -> Result<i64, RepoError> {
        next_from_block(&mut self.duenio_next_val, &mut self.duenio_block)
    }

    fn next_mascota_id(&mut self) -> Result<i64, RepoError> {
        next_from_block(&mut self.mascota_next_val, &mut self.mascota_block)
    }

    fn validate_owner_constraints(
        &self,
        owner_id: Option<i64>,
        self_mascota_id: Option<i64>,
    ) -> Result<(), RepoError> {
        let Some(oid) = owner_id else {
            return Ok(());
        };
        if !self.duenios.contains_key(&oid) {
            return Err(RepoError::FkViolation(format!(
                "Cannot add or update a child row: duenio id_duenio={oid} does not exist"
            )));
        }
        let duplicate = self
            .mascotas
            .values()
            .any(|m| m.id_duenio == Some(oid) && Some(m.id) != self_mascota_id);
        if duplicate {
            return Err(RepoError::UniqueViolation(format!(
                "Duplicate entry '{oid}' for key 'mascota.id_duenio'"
            )));
        }
        Ok(())
    }
}

fn next_from_block(
    db_next_val: &mut i64,
    block_slot: &mut Option<SequenceBlock>,
) -> Result<i64, RepoError> {
    if let Some(ref mut block) = block_slot {
        if let Some(id) = block.take() {
            return Ok(id);
        }
    }
    let mut fresh = compute_block(*db_next_val)?;
    *db_next_val = fresh.next_db_val;
    let id = fresh
        .take()
        .ok_or_else(|| RepoError::Database("empty sequence block".to_string()))?;
    *block_slot = Some(fresh);
    Ok(id)
}

/// Thread-safe in-memory repository enforcing the exact Hibernate 6 / MySQL 8.0 rules:
/// - Pooled sequence block-50 IDs (never incremented by 1)
/// - FK enforcement (1451 on owner delete, 1452 on missing owner FK)
/// - `@OneToOne` UNIQUE constraint on `mascota.id_duenio` (1062)
/// - Transient nested owner rejection (`id_duenio = None`)
/// - Ghost-insert on unknown non-null ID when `allow_ghost_insert` is true
/// - Nested owner fields are never written back to `duenio`
#[derive(Clone, Default)]
pub struct InMemoryRepository {
    store: Arc<RwLock<Store>>,
}

impl InMemoryRepository {
    pub fn new() -> Self {
        Self::default()
    }

    /// Snapshot current `duenio_seq.next_val` for tests verifying block-50 progression.
    pub async fn duenio_seq_next_val(&self) -> i64 {
        self.store.read().await.duenio_next_val
    }

    /// Snapshot current `mascota_seq.next_val` for tests verifying block-50 progression.
    pub async fn mascota_seq_next_val(&self) -> i64 {
        self.store.read().await.mascota_next_val
    }

    /// Seed a small fixed synthetic dataset for demo mode: 3 owners and 3 pets
    /// (one `Perro`/`Caniche`), each pet linked to a different existing owner.
    ///
    /// Rows are inserted through `save_duenio`/`save_mascota` so IDs come from the
    /// Hibernate-style block-50 allocator (owners 1..=3, pets 1..=3) and the FK/UNIQUE
    /// rules apply unchanged. `STRICT_PARITY=true` serves this dataset without NPE paths:
    /// every pet has an owner and non-null `especie`/`raza`.
    /// Returns `(owners, pets)` inserted.
    pub async fn seed_demo_data(&self) -> Result<(usize, usize), RepoError> {
        let pairs = [
            (
                demo_duenio("30111222", "Ana", "Gomez", "555-0101"),
                "Firulais",
                "Perro",
                "Caniche",
                "Blanco",
            ),
            (
                demo_duenio("31222333", "Bruno", "Diaz", "555-0102"),
                "Mishi",
                "Gato",
                "Siames",
                "Gris",
            ),
            (
                demo_duenio("32333444", "Carla", "Ruiz", "555-0103"),
                "Toby",
                "Perro",
                "Beagle",
                "Cafe",
            ),
        ];
        let count = pairs.len();
        for (owner, nombre, especie, raza, color) in pairs {
            let SaveOutcome::Inserted(owner) = self.save_duenio(owner, false).await? else {
                return Err(RepoError::Database("demo seed: expected insert".into()));
            };
            let pet = Mascota {
                nombre: Some(nombre.into()),
                especie: Some(especie.into()),
                raza: Some(raza.into()),
                color: Some(color.into()),
                duenio: Some(owner),
                ..Default::default()
            };
            self.save_mascota(pet, false).await?;
        }
        Ok((count, count))
    }
}

fn demo_duenio(dni: &str, nombre: &str, apellido: &str, celular: &str) -> Duenio {
    Duenio {
        id_duenio: None,
        dni: Some(dni.to_string()),
        nombre: Some(nombre.to_string()),
        apellido: Some(apellido.to_string()),
        celular: Some(celular.to_string()),
    }
}

#[async_trait]
impl ClinicRepository for InMemoryRepository {
    async fn list_duenios(&self) -> Result<Vec<Duenio>, RepoError> {
        let store = self.store.read().await;
        Ok(store.duenios.values().cloned().collect())
    }

    async fn find_duenio(&self, id: i64) -> Result<Option<Duenio>, RepoError> {
        let store = self.store.read().await;
        Ok(store.duenios.get(&id).cloned())
    }

    async fn save_duenio(
        &self,
        mut duenio: Duenio,
        allow_ghost_insert: bool,
    ) -> Result<SaveOutcome<Duenio>, RepoError> {
        let mut store = self.store.write().await;
        match duenio.id_duenio {
            None => {
                let id = store.next_duenio_id()?;
                duenio.id_duenio = Some(id);
                store.duenios.insert(id, duenio.clone());
                Ok(SaveOutcome::Inserted(duenio))
            }
            Some(id) => {
                if store.duenios.contains_key(&id) {
                    store.duenios.insert(id, duenio.clone());
                    Ok(SaveOutcome::Updated(duenio))
                } else if allow_ghost_insert {
                    let assigned_id = store.next_duenio_id()?;
                    duenio.id_duenio = Some(assigned_id);
                    store.duenios.insert(assigned_id, duenio);
                    Ok(SaveOutcome::GhostInserted { assigned_id })
                } else {
                    Err(RepoError::NotFound)
                }
            }
        }
    }

    async fn delete_duenio(&self, id: i64) -> Result<bool, RepoError> {
        let mut store = self.store.write().await;
        if !store.duenios.contains_key(&id) {
            return Ok(false);
        }
        let referenced = store.mascotas.values().any(|m| m.id_duenio == Some(id));
        if referenced {
            return Err(RepoError::FkViolation(format!(
                "Cannot delete or update a parent row: duenio id_duenio={id} is referenced by mascota"
            )));
        }
        store.duenios.remove(&id);
        Ok(true)
    }

    async fn list_mascotas(&self) -> Result<Vec<Mascota>, RepoError> {
        let store = self.store.read().await;
        Ok(store
            .mascotas
            .values()
            .map(|m| Mascota {
                id: Some(m.id),
                nombre: m.nombre.clone(),
                especie: m.especie.clone(),
                raza: m.raza.clone(),
                color: m.color.clone(),
                duenio: m.id_duenio.and_then(|oid| store.duenios.get(&oid).cloned()),
            })
            .collect())
    }

    async fn save_mascota(
        &self,
        mut mascota: Mascota,
        allow_ghost_insert: bool,
    ) -> Result<SaveOutcome<Mascota>, RepoError> {
        let owner_id = match mascota.duenio.as_ref() {
            None => None,
            Some(d) => Some(d.id_duenio.ok_or(RepoError::TransientOwner)?),
        };

        let mut store = self.store.write().await;
        match mascota.id {
            None => {
                store.validate_owner_constraints(owner_id, None)?;
                let id = store.next_mascota_id()?;
                store.mascotas.insert(
                    id,
                    StoredMascota {
                        id,
                        nombre: mascota.nombre.clone(),
                        especie: mascota.especie.clone(),
                        raza: mascota.raza.clone(),
                        color: mascota.color.clone(),
                        id_duenio: owner_id,
                    },
                );
                mascota.id = Some(id);
                mascota.duenio = owner_id.and_then(|oid| store.duenios.get(&oid).cloned());
                Ok(SaveOutcome::Inserted(mascota))
            }
            Some(id) => {
                if store.mascotas.contains_key(&id) {
                    store.validate_owner_constraints(owner_id, Some(id))?;
                    store.mascotas.insert(
                        id,
                        StoredMascota {
                            id,
                            nombre: mascota.nombre.clone(),
                            especie: mascota.especie.clone(),
                            raza: mascota.raza.clone(),
                            color: mascota.color.clone(),
                            id_duenio: owner_id,
                        },
                    );
                    mascota.duenio = owner_id.and_then(|oid| store.duenios.get(&oid).cloned());
                    Ok(SaveOutcome::Updated(mascota))
                } else if allow_ghost_insert {
                    store.validate_owner_constraints(owner_id, None)?;
                    let assigned_id = store.next_mascota_id()?;
                    store.mascotas.insert(
                        assigned_id,
                        StoredMascota {
                            id: assigned_id,
                            nombre: mascota.nombre.clone(),
                            especie: mascota.especie.clone(),
                            raza: mascota.raza.clone(),
                            color: mascota.color.clone(),
                            id_duenio: owner_id,
                        },
                    );
                    Ok(SaveOutcome::GhostInserted { assigned_id })
                } else {
                    Err(RepoError::NotFound)
                }
            }
        }
    }

    async fn delete_mascota(&self, id: i64) -> Result<bool, RepoError> {
        let mut store = self.store.write().await;
        Ok(store.mascotas.remove(&id).is_some())
    }
}

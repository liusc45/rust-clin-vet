pub mod in_memory;
pub mod mysql;
pub mod sequence;

use async_trait::async_trait;

use crate::error::RepoError;
use crate::models::{Duenio, Mascota};

/// Outcome of `save_duenio` / `save_mascota`, mirroring Hibernate 6.4 `persist` vs `merge`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveOutcome<T> {
    /// Input had `id = None`; row was inserted with a newly generated sequence/auto-inc ID.
    Inserted(T),
    /// Input had `id = Some(existing)`; existing row was fully overwritten.
    Updated(T),
    /// Strict parity only: input had `id = Some(missing)`; Hibernate `merge` inserted a
    /// ghost row with a NEW generated ID while keeping the caller's original ID unchanged.
    GhostInserted { assigned_id: i64 },
}

/// Persistence contract shared by MySQL (SQLx runtime queries) and the in-memory test fake.
#[async_trait]
pub trait ClinicRepository: Send + Sync {
    async fn list_duenios(&self) -> Result<Vec<Duenio>, RepoError>;
    async fn find_duenio(&self, id: i64) -> Result<Option<Duenio>, RepoError>;
    async fn save_duenio(
        &self,
        duenio: Duenio,
        allow_ghost_insert: bool,
    ) -> Result<SaveOutcome<Duenio>, RepoError>;
    /// Delete owner by ID. Returns `true` if a row was deleted, `false` if no row matched.
    async fn delete_duenio(&self, id: i64) -> Result<bool, RepoError>;

    async fn list_mascotas(&self) -> Result<Vec<Mascota>, RepoError>;
    async fn save_mascota(
        &self,
        mascota: Mascota,
        allow_ghost_insert: bool,
    ) -> Result<SaveOutcome<Mascota>, RepoError>;
    /// Delete pet by ID. Returns `true` if a row was deleted, `false` if no row matched.
    async fn delete_mascota(&self, id: i64) -> Result<bool, RepoError>;
}

pub use in_memory::InMemoryRepository;
pub use mysql::MysqlRepository;

use async_trait::async_trait;
use sqlx::{MySqlPool, Row};

use crate::db::table_exists;
use crate::error::RepoError;
use crate::models::{Duenio, Mascota};
use crate::repositories::sequence::{PooledSequenceAllocator, SequenceTable};
use crate::repositories::{ClinicRepository, SaveOutcome};

/// MySQL repository using SQLx runtime queries only (no compile-time macros, no `.sqlx` cache).
#[derive(Clone)]
pub struct MysqlRepository {
    pool: MySqlPool,
    duenio_seq: Option<PooledSequenceAllocator>,
    mascota_seq: Option<PooledSequenceAllocator>,
}

impl MysqlRepository {
    /// Build a repository, detecting Hibernate `*_seq` tables vs `AUTO_INCREMENT` fallback.
    pub async fn new(pool: MySqlPool) -> Result<Self, sqlx::Error> {
        let has_duenio_seq = table_exists(&pool, SequenceTable::Duenio.as_str()).await?;
        let has_mascota_seq = table_exists(&pool, SequenceTable::Mascota.as_str()).await?;

        Ok(Self {
            pool,
            duenio_seq: has_duenio_seq.then(|| PooledSequenceAllocator::new(SequenceTable::Duenio)),
            mascota_seq: has_mascota_seq
                .then(|| PooledSequenceAllocator::new(SequenceTable::Mascota)),
        })
    }

    async fn insert_duenio_row(&self, duenio: &Duenio) -> Result<i64, RepoError> {
        match &self.duenio_seq {
            Some(seq) => {
                let id = seq.next_id(&self.pool).await?;
                sqlx::query(
                    "INSERT INTO duenio (id_duenio, dni, nombre, apellido, celular) \
                     VALUES (?, ?, ?, ?, ?)",
                )
                .bind(id)
                .bind(&duenio.dni)
                .bind(&duenio.nombre)
                .bind(&duenio.apellido)
                .bind(&duenio.celular)
                .execute(&self.pool)
                .await
                .map_err(map_sqlx_error)?;
                Ok(id)
            }
            None => {
                let res = sqlx::query(
                    "INSERT INTO duenio (dni, nombre, apellido, celular) VALUES (?, ?, ?, ?)",
                )
                .bind(&duenio.dni)
                .bind(&duenio.nombre)
                .bind(&duenio.apellido)
                .bind(&duenio.celular)
                .execute(&self.pool)
                .await
                .map_err(map_sqlx_error)?;
                i64::try_from(res.last_insert_id())
                    .map_err(|e| RepoError::Database(format!("invalid LAST_INSERT_ID: {e}")))
            }
        }
    }

    async fn insert_mascota_row(
        &self,
        mascota: &Mascota,
        owner_id: Option<i64>,
    ) -> Result<i64, RepoError> {
        match &self.mascota_seq {
            Some(seq) => {
                let id = seq.next_id(&self.pool).await?;
                sqlx::query(
                    "INSERT INTO mascota (id, nombre, especie, raza, color, id_duenio) \
                     VALUES (?, ?, ?, ?, ?, ?)",
                )
                .bind(id)
                .bind(&mascota.nombre)
                .bind(&mascota.especie)
                .bind(&mascota.raza)
                .bind(&mascota.color)
                .bind(owner_id)
                .execute(&self.pool)
                .await
                .map_err(map_sqlx_error)?;
                Ok(id)
            }
            None => {
                let res = sqlx::query(
                    "INSERT INTO mascota (nombre, especie, raza, color, id_duenio) \
                     VALUES (?, ?, ?, ?, ?)",
                )
                .bind(&mascota.nombre)
                .bind(&mascota.especie)
                .bind(&mascota.raza)
                .bind(&mascota.color)
                .bind(owner_id)
                .execute(&self.pool)
                .await
                .map_err(map_sqlx_error)?;
                i64::try_from(res.last_insert_id())
                    .map_err(|e| RepoError::Database(format!("invalid LAST_INSERT_ID: {e}")))
            }
        }
    }
}

#[async_trait]
impl ClinicRepository for MysqlRepository {
    async fn list_duenios(&self) -> Result<Vec<Duenio>, RepoError> {
        let rows = sqlx::query("SELECT id_duenio, dni, nombre, apellido, celular FROM duenio")
            .fetch_all(&self.pool)
            .await
            .map_err(map_sqlx_error)?;

        rows.into_iter()
            .map(|r| {
                Ok(Duenio {
                    id_duenio: r.try_get("id_duenio").map_err(map_sqlx_error)?,
                    dni: r.try_get("dni").map_err(map_sqlx_error)?,
                    nombre: r.try_get("nombre").map_err(map_sqlx_error)?,
                    apellido: r.try_get("apellido").map_err(map_sqlx_error)?,
                    celular: r.try_get("celular").map_err(map_sqlx_error)?,
                })
            })
            .collect()
    }

    async fn find_duenio(&self, id: i64) -> Result<Option<Duenio>, RepoError> {
        let row = sqlx::query(
            "SELECT id_duenio, dni, nombre, apellido, celular FROM duenio WHERE id_duenio = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx_error)?;

        match row {
            Some(r) => Ok(Some(Duenio {
                id_duenio: r.try_get("id_duenio").map_err(map_sqlx_error)?,
                dni: r.try_get("dni").map_err(map_sqlx_error)?,
                nombre: r.try_get("nombre").map_err(map_sqlx_error)?,
                apellido: r.try_get("apellido").map_err(map_sqlx_error)?,
                celular: r.try_get("celular").map_err(map_sqlx_error)?,
            })),
            None => Ok(None),
        }
    }

    async fn save_duenio(
        &self,
        mut duenio: Duenio,
        allow_ghost_insert: bool,
    ) -> Result<SaveOutcome<Duenio>, RepoError> {
        match duenio.id_duenio {
            None => {
                let id = self.insert_duenio_row(&duenio).await?;
                duenio.id_duenio = Some(id);
                Ok(SaveOutcome::Inserted(duenio))
            }
            Some(id) => {
                let exists: i64 =
                    sqlx::query_scalar("SELECT COUNT(*) FROM duenio WHERE id_duenio = ?")
                        .bind(id)
                        .fetch_one(&self.pool)
                        .await
                        .map_err(map_sqlx_error)?;

                if exists > 0 {
                    sqlx::query(
                        "UPDATE duenio SET dni = ?, nombre = ?, apellido = ?, celular = ? \
                         WHERE id_duenio = ?",
                    )
                    .bind(&duenio.dni)
                    .bind(&duenio.nombre)
                    .bind(&duenio.apellido)
                    .bind(&duenio.celular)
                    .bind(id)
                    .execute(&self.pool)
                    .await
                    .map_err(map_sqlx_error)?;
                    Ok(SaveOutcome::Updated(duenio))
                } else if allow_ghost_insert {
                    let assigned_id = self.insert_duenio_row(&duenio).await?;
                    Ok(SaveOutcome::GhostInserted { assigned_id })
                } else {
                    Err(RepoError::NotFound)
                }
            }
        }
    }

    async fn delete_duenio(&self, id: i64) -> Result<bool, RepoError> {
        let res = sqlx::query("DELETE FROM duenio WHERE id_duenio = ?")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_sqlx_error)?;
        Ok(res.rows_affected() > 0)
    }

    async fn list_mascotas(&self) -> Result<Vec<Mascota>, RepoError> {
        let rows = sqlx::query(
            "SELECT m.id, m.nombre, m.especie, m.raza, m.color, \
                    d.id_duenio AS d_id_duenio, d.dni AS d_dni, \
                    d.nombre AS d_nombre, d.apellido AS d_apellido, d.celular AS d_celular \
             FROM mascota m \
             LEFT JOIN duenio d ON m.id_duenio = d.id_duenio",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx_error)?;

        rows.into_iter()
            .map(|r| {
                let d_id: Option<i64> = r.try_get("d_id_duenio").map_err(map_sqlx_error)?;
                let duenio = match d_id {
                    Some(id_duenio) => Some(Duenio {
                        id_duenio: Some(id_duenio),
                        dni: r.try_get("d_dni").map_err(map_sqlx_error)?,
                        nombre: r.try_get("d_nombre").map_err(map_sqlx_error)?,
                        apellido: r.try_get("d_apellido").map_err(map_sqlx_error)?,
                        celular: r.try_get("d_celular").map_err(map_sqlx_error)?,
                    }),
                    None => None,
                };
                Ok(Mascota {
                    id: r.try_get("id").map_err(map_sqlx_error)?,
                    nombre: r.try_get("nombre").map_err(map_sqlx_error)?,
                    especie: r.try_get("especie").map_err(map_sqlx_error)?,
                    raza: r.try_get("raza").map_err(map_sqlx_error)?,
                    color: r.try_get("color").map_err(map_sqlx_error)?,
                    duenio,
                })
            })
            .collect()
    }

    async fn save_mascota(
        &self,
        mut mascota: Mascota,
        allow_ghost_insert: bool,
    ) -> Result<SaveOutcome<Mascota>, RepoError> {
        let owner_id = extract_owner_id(mascota.duenio.as_ref())?;

        match mascota.id {
            None => {
                let id = self.insert_mascota_row(&mascota, owner_id).await?;
                mascota.id = Some(id);
                mascota.duenio = match owner_id {
                    Some(oid) => self.find_duenio(oid).await?,
                    None => None,
                };
                Ok(SaveOutcome::Inserted(mascota))
            }
            Some(id) => {
                let exists: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM mascota WHERE id = ?")
                    .bind(id)
                    .fetch_one(&self.pool)
                    .await
                    .map_err(map_sqlx_error)?;

                if exists > 0 {
                    sqlx::query(
                        "UPDATE mascota SET nombre = ?, especie = ?, raza = ?, color = ?, \
                         id_duenio = ? WHERE id = ?",
                    )
                    .bind(&mascota.nombre)
                    .bind(&mascota.especie)
                    .bind(&mascota.raza)
                    .bind(&mascota.color)
                    .bind(owner_id)
                    .bind(id)
                    .execute(&self.pool)
                    .await
                    .map_err(map_sqlx_error)?;
                    mascota.duenio = match owner_id {
                        Some(oid) => self.find_duenio(oid).await?,
                        None => None,
                    };
                    Ok(SaveOutcome::Updated(mascota))
                } else if allow_ghost_insert {
                    let assigned_id = self.insert_mascota_row(&mascota, owner_id).await?;
                    Ok(SaveOutcome::GhostInserted { assigned_id })
                } else {
                    Err(RepoError::NotFound)
                }
            }
        }
    }

    async fn delete_mascota(&self, id: i64) -> Result<bool, RepoError> {
        let res = sqlx::query("DELETE FROM mascota WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_sqlx_error)?;
        Ok(res.rows_affected() > 0)
    }
}

fn extract_owner_id(duenio: Option<&Duenio>) -> Result<Option<i64>, RepoError> {
    match duenio {
        None => Ok(None),
        Some(d) => match d.id_duenio {
            Some(id) => Ok(Some(id)),
            None => Err(RepoError::TransientOwner),
        },
    }
}

fn map_sqlx_error(err: sqlx::Error) -> RepoError {
    if let sqlx::Error::Database(db_err) = &err {
        if let Some(mysql_err) = db_err.try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>() {
            return match mysql_err.number() {
                1451 | 1452 => RepoError::FkViolation(mysql_err.message().to_string()),
                1062 => RepoError::UniqueViolation(mysql_err.message().to_string()),
                _ => RepoError::Database(mysql_err.message().to_string()),
            };
        }
    }
    RepoError::Database(err.to_string())
}

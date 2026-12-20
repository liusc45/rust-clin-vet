use std::sync::Arc;

use crate::dto::MascoDuenioDTO;
use crate::error::AppError;
use crate::models::{Duenio, Mascota};
use crate::repositories::{ClinicRepository, SaveOutcome};

/// Domain service encapsulating Phase 1 strict parity and Phase 2 clean-mode behavior.
#[derive(Clone)]
pub struct ClinicService {
    repo: Arc<dyn ClinicRepository>,
    strict_parity: bool,
}

impl ClinicService {
    pub fn new(repo: Arc<dyn ClinicRepository>, strict_parity: bool) -> Self {
        Self {
            repo,
            strict_parity,
        }
    }

    pub fn strict_parity(&self) -> bool {
        self.strict_parity
    }

    pub async fn list_duenios(&self, path: &str, html: bool) -> Result<Vec<Duenio>, AppError> {
        self.repo
            .list_duenios()
            .await
            .map_err(|e| AppError::from_repo(e, path, self.strict_parity, html))
    }

    pub async fn create_duenio(
        &self,
        mut duenio: Duenio,
        path: &str,
        html: bool,
    ) -> Result<(), AppError> {
        if !self.strict_parity {
            duenio.id_duenio = None;
        }
        self.repo
            .save_duenio(duenio, self.strict_parity)
            .await
            .map(|_| ())
            .map_err(|e| AppError::from_repo(e, path, self.strict_parity, html))
    }

    pub async fn delete_duenio(&self, id: i64, path: &str, html: bool) -> Result<(), AppError> {
        let deleted = self
            .repo
            .delete_duenio(id)
            .await
            .map_err(|e| AppError::from_repo(e, path, self.strict_parity, html))?;
        if !deleted && !self.strict_parity {
            return Err(AppError::not_found(path, html));
        }
        Ok(())
    }

    /// Mirrors `DuenioController.editPersona`:
    /// - Calls `save_duenio`, then re-reads `find_duenio(original_id)` in strict parity mode:
    ///   - `id_duenio = None`: `persist` inserts a new row and returns it.
    ///   - `id_duenio = Some(missing)`: `merge` ghost-inserts a row with a NEW sequence id,
    ///     then `find_duenio(original_id)` yields `None` -> empty 200 0-byte response.
    ///   - `id_duenio = Some(existing)`: overwrites row and returns it.
    /// - In clean mode (`STRICT_PARITY=false`): missing/null `id_duenio` -> `404 Not Found`.
    pub async fn edit_duenio(
        &self,
        duenio: Duenio,
        path: &str,
        html: bool,
    ) -> Result<Option<Duenio>, AppError> {
        if !self.strict_parity {
            let id = duenio
                .id_duenio
                .ok_or_else(|| AppError::not_found(path, html))?;
            let mut to_update = duenio;
            to_update.id_duenio = Some(id);
            let outcome = self
                .repo
                .save_duenio(to_update, false)
                .await
                .map_err(|e| AppError::from_repo(e, path, false, html))?;
            return match outcome {
                SaveOutcome::Updated(d) | SaveOutcome::Inserted(d) => Ok(Some(d)),
                SaveOutcome::GhostInserted { .. } => Err(AppError::not_found(path, html)),
            };
        }

        let original_id = duenio.id_duenio;
        let outcome = self
            .repo
            .save_duenio(duenio, true)
            .await
            .map_err(|e| AppError::from_repo(e, path, true, html))?;

        match (original_id, outcome) {
            (None, SaveOutcome::Inserted(saved)) => Ok(Some(saved)),
            (Some(id), _) => self
                .repo
                .find_duenio(id)
                .await
                .map_err(|e| AppError::from_repo(e, path, true, html)),
            (None, _) => Ok(None),
        }
    }

    pub async fn list_mascotas(&self, path: &str, html: bool) -> Result<Vec<Mascota>, AppError> {
        self.repo
            .list_mascotas()
            .await
            .map_err(|e| AppError::from_repo(e, path, self.strict_parity, html))
    }

    pub async fn create_mascota(
        &self,
        mut mascota: Mascota,
        path: &str,
        html: bool,
    ) -> Result<(), AppError> {
        if !self.strict_parity {
            mascota.id = None;
        }
        self.repo
            .save_mascota(mascota, self.strict_parity)
            .await
            .map(|_| ())
            .map_err(|e| AppError::from_repo(e, path, self.strict_parity, html))
    }

    pub async fn delete_mascota(
        &self,
        id_mascota: i64,
        path: &str,
        html: bool,
    ) -> Result<(), AppError> {
        let deleted = self
            .repo
            .delete_mascota(id_mascota)
            .await
            .map_err(|e| AppError::from_repo(e, path, self.strict_parity, html))?;
        if !deleted && !self.strict_parity {
            return Err(AppError::not_found(path, html));
        }
        Ok(())
    }

    pub async fn edit_mascota(
        &self,
        mascota: Mascota,
        path: &str,
        html: bool,
    ) -> Result<(), AppError> {
        if !self.strict_parity && mascota.id.is_none() {
            return Err(AppError::not_found(path, html));
        }
        self.repo
            .save_mascota(mascota, self.strict_parity)
            .await
            .map(|_| ())
            .map_err(|e| AppError::from_repo(e, path, self.strict_parity, html))
    }

    pub async fn get_caniches(&self, path: &str, html: bool) -> Result<Vec<Mascota>, AppError> {
        let mascotas = self.list_mascotas(path, html).await?;
        filter_caniches(mascotas, self.strict_parity, path, html)
    }

    pub async fn get_masco_duenios(
        &self,
        path: &str,
        html: bool,
    ) -> Result<Vec<MascoDuenioDTO>, AppError> {
        let mascotas = self.list_mascotas(path, html).await?;
        for masco in &mascotas {
            tracing::debug!(nombre = ?masco.nombre, "mapping mascota to MascoDuenioDTO");
        }
        build_masco_duenios(mascotas, self.strict_parity, path, html)
    }
}

/// Pure Java-parity filter for `GET /mascotas/traer-caniches`.
///
/// Reproduces `masco.getEspecie().equalsIgnoreCase("perro") && masco.getRaza().equalsIgnoreCase("caniche")`:
/// - When `strict_parity` is `true`:
///   - `especie == None` -> `500` (NPE)
///   - `especie` matches `"perro"` (case-insensitive) AND `raza == None` -> `500` (NPE)
///   - `especie` is `Some` and does NOT match `"perro"` -> short-circuits safely even if `raza == None`
/// - When `strict_parity` is `false`: tolerates `None` in both `especie` and `raza`.
pub fn filter_caniches(
    mascotas: Vec<Mascota>,
    strict_parity: bool,
    path: &str,
    html: bool,
) -> Result<Vec<Mascota>, AppError> {
    let mut out = Vec::new();
    for masco in mascotas {
        if strict_parity {
            let especie = masco.especie.as_deref().ok_or_else(|| {
                AppError::internal(path, "NullPointerException: mascota.especie is null", html)
            })?;
            if equals_ignore_case(especie, "perro") {
                let raza = masco.raza.as_deref().ok_or_else(|| {
                    AppError::internal(path, "NullPointerException: mascota.raza is null", html)
                })?;
                if equals_ignore_case(raza, "caniche") {
                    out.push(masco);
                }
            }
        } else {
            let is_perro = masco
                .especie
                .as_deref()
                .is_some_and(|e| equals_ignore_case(e, "perro"));
            let is_caniche = masco
                .raza
                .as_deref()
                .is_some_and(|r| equals_ignore_case(r, "caniche"));
            if is_perro && is_caniche {
                out.push(masco);
            }
        }
    }
    Ok(out)
}

/// Pure Java-parity DTO builder for `GET /mascotas/traer-duenios`.
///
/// - When `strict_parity` is `true`: `duenio == None` on any pet -> `500` (NPE).
/// - When `strict_parity` is `false`: tolerates `duenio == None` (`nombre_duenio`/`apellido_duenio` = `None`).
pub fn build_masco_duenios(
    mascotas: Vec<Mascota>,
    strict_parity: bool,
    path: &str,
    html: bool,
) -> Result<Vec<MascoDuenioDTO>, AppError> {
    let mut out = Vec::with_capacity(mascotas.len());
    for masco in mascotas {
        let (nombre_duenio, apellido_duenio) = match masco.duenio {
            Some(duenio) => (duenio.nombre, duenio.apellido),
            None if strict_parity => {
                return Err(AppError::internal(
                    path,
                    "NullPointerException: mascota.duenio is null",
                    html,
                ));
            }
            None => (None, None),
        };
        out.push(MascoDuenioDTO {
            nombre_mascota: masco.nombre,
            especie: masco.especie,
            raza: masco.raza,
            nombre_duenio,
            apellido_duenio,
        });
    }
    Ok(out)
}

fn equals_ignore_case(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

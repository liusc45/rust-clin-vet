use serde::{Deserialize, Serialize};

/// Owner entity matching Java `com.todocodeacademy.clinica_veterinaria.model.Duenio`.
///
/// Exact JSON field names (`id_duenio`, `dni`, `nombre`, `apellido`, `celular`).
/// `Option::None` serializes as `null` and unknown JSON properties are ignored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Duenio {
    #[serde(default)]
    pub id_duenio: Option<i64>,
    #[serde(default)]
    pub dni: Option<String>,
    #[serde(default)]
    pub nombre: Option<String>,
    #[serde(default)]
    pub apellido: Option<String>,
    #[serde(default)]
    pub celular: Option<String>,
}

/// Pet entity matching Java `com.todocodeacademy.clinica_veterinaria.model.Mascota`.
///
/// Exact JSON field names (`id`, `nombre`, `especie`, `raza`, `color`, `duenio`).
/// `Option::None` serializes as `null` and unknown JSON properties are ignored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Mascota {
    #[serde(default)]
    pub id: Option<i64>,
    #[serde(default)]
    pub nombre: Option<String>,
    #[serde(default)]
    pub especie: Option<String>,
    #[serde(default)]
    pub raza: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub duenio: Option<Duenio>,
}

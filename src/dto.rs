use serde::{Deserialize, Serialize};

/// Combined pet + owner response DTO matching Java `MascoDuenioDTO`.
///
/// Exact JSON field names:
/// `nombre_mascota`, `especie`, `raza`, `nombre_duenio`, `apellido_duenio`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MascoDuenioDTO {
    #[serde(default)]
    pub nombre_mascota: Option<String>,
    #[serde(default)]
    pub especie: Option<String>,
    #[serde(default)]
    pub raza: Option<String>,
    #[serde(default)]
    pub nombre_duenio: Option<String>,
    #[serde(default)]
    pub apellido_duenio: Option<String>,
}

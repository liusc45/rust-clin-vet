use std::collections::HashMap;

use rust_clin_vet::config::{demo_flag_from_args, Config, ConfigError};
use rust_clin_vet::dto::MascoDuenioDTO;
use rust_clin_vet::error::AppError;
use rust_clin_vet::models::{Duenio, Mascota};
use rust_clin_vet::repositories::sequence::{compute_block, ALLOCATION_SIZE};
use rust_clin_vet::services::{build_masco_duenios, filter_caniches};
use serde_json::json;

#[test]
fn config_uses_database_url_and_defaults() {
    let vars = HashMap::from([("DATABASE_URL", "mysql://u:supersecret@db:3306/vet")]);
    let cfg = Config::from_lookup(|k| vars.get(k).map(|s| s.to_string())).unwrap();
    assert_eq!(cfg.port, 8080);
    assert!(cfg.strict_parity);
    assert_eq!(cfg.db_max_connections, 10);
    let debug = format!("{cfg:?}");
    assert!(!debug.contains("supersecret"));
    assert!(debug.contains("[REDACTED]"));
}

#[test]
fn config_builds_url_from_components_and_parses_flags() {
    let vars = HashMap::from([
        ("DB_HOST", "mysql_rust"),
        ("DB_PORT", "3307"),
        ("DB_USER", "app_user"),
        ("DB_PASSWORD", "p@ss/w:rd"),
        ("DB_NAME", "clinica_veterinaria"),
        ("PORT", "8081"),
        ("STRICT_PARITY", "false"),
        ("DB_MAX_CONNECTIONS", "5"),
    ]);
    let cfg = Config::from_lookup(|k| vars.get(k).map(|s| s.to_string())).unwrap();
    assert_eq!(cfg.port, 8081);
    assert!(!cfg.strict_parity);
    assert_eq!(cfg.db_max_connections, 5);
    assert!(cfg.database_url.contains("p%40ss%2Fw%3Ard"));
    assert!(!format!("{cfg:?}").contains("p%40ss"));
}

#[test]
fn config_rejects_missing_or_invalid_values() {
    assert!(matches!(
        Config::from_lookup(|_| None),
        Err(ConfigError::MissingDatabaseConfig)
    ));
    let bad_port = HashMap::from([
        ("DATABASE_URL", "mysql://u:p@h/d"),
        ("PORT", "not-a-port"),
    ]);
    assert!(matches!(
        Config::from_lookup(|k| bad_port.get(k).map(|s| s.to_string())),
        Err(ConfigError::InvalidPort(_))
    ));
    let bad_flag = HashMap::from([
        ("DATABASE_URL", "mysql://u:p@h/d"),
        ("STRICT_PARITY", "maybe"),
    ]);
    assert!(matches!(
        Config::from_lookup(|k| bad_flag.get(k).map(|s| s.to_string())),
        Err(ConfigError::InvalidStrictParity(_))
    ));
}

#[test]
fn config_demo_mode_skips_database_and_parses_cli_flag() {
    // DEMO_MODE=true with no DB configuration: no error and empty (unused) DSN.
    let vars = HashMap::from([("DEMO_MODE", "true")]);
    let cfg = Config::from_lookup(|k| vars.get(k).map(|s| s.to_string())).unwrap();
    assert!(cfg.demo_mode);
    assert_eq!(cfg.database_url, "");
    assert!(cfg.strict_parity);

    // The demo does not even request database settings.
    Config::from_lookup(|key| {
        assert!(!key.starts_with("DB_") && key != "DATABASE_URL");
        (key == "DEMO_MODE").then(|| "true".to_owned())
    })
    .unwrap();

    // STRICT_PARITY still applies inside demo mode.
    let vars = HashMap::from([("DEMO_MODE", "true"), ("STRICT_PARITY", "false")]);
    let cfg = Config::from_lookup(|k| vars.get(k).map(|s| s.to_string())).unwrap();
    assert!(cfg.demo_mode);
    assert!(!cfg.strict_parity);

    // PORT validation is unchanged in demo mode.
    let vars = HashMap::from([("DEMO_MODE", "true"), ("PORT", "not-a-port")]);
    assert!(matches!(
        Config::from_lookup(|k| vars.get(k).map(|s| s.to_string())),
        Err(ConfigError::InvalidPort(_))
    ));

    // Invalid DEMO_MODE value is rejected.
    let vars = HashMap::from([("DEMO_MODE", "maybe")]);
    assert!(matches!(
        Config::from_lookup(|k| vars.get(k).map(|s| s.to_string())),
        Err(ConfigError::InvalidDemoMode(_))
    ));

    // DEMO_MODE=false keeps the MySQL requirement.
    let vars = HashMap::from([("DEMO_MODE", "false")]);
    assert!(matches!(
        Config::from_lookup(|k| vars.get(k).map(|s| s.to_string())),
        Err(ConfigError::MissingDatabaseConfig)
    ));

    // --demo CLI flag detection.
    assert!(demo_flag_from_args([
        "rust-clin-vet".to_string(),
        "--demo".to_string()
    ]));
    assert!(!demo_flag_from_args(["rust-clin-vet".to_string()]));
}

#[test]
fn json_serializes_nulls_and_ignores_unknown_fields() {
    let d: Duenio = serde_json::from_value(json!({
        "nombre": "Ana",
        "extra_ignored": 42
    }))
    .unwrap();
    assert_eq!(d.id_duenio, None);
    assert_eq!(d.dni, None);
    assert_eq!(d.nombre.as_deref(), Some("Ana"));
    assert_eq!(d.apellido, None);
    assert_eq!(d.celular, None);

    let serialized = serde_json::to_value(&d).unwrap();
    assert_eq!(
        serialized,
        json!({
            "id_duenio": null,
            "dni": null,
            "nombre": "Ana",
            "apellido": null,
            "celular": null
        })
    );

    let m: Mascota = serde_json::from_value(json!({
        "id": 7,
        "nombre": "Firu",
        "unknown": true,
        "duenio": {
            "id_duenio": 3,
            "nombre": "Luis"
        }
    }))
    .unwrap();
    let m_json = serde_json::to_value(&m).unwrap();
    assert_eq!(
        m_json,
        json!({
            "id": 7,
            "nombre": "Firu",
            "especie": null,
            "raza": null,
            "color": null,
            "duenio": {
                "id_duenio": 3,
                "dni": null,
                "nombre": "Luis",
                "apellido": null,
                "celular": null
            }
        })
    );

    let dto = MascoDuenioDTO {
        nombre_mascota: Some("Firu".into()),
        especie: Some("Perro".into()),
        raza: Some("Caniche".into()),
        nombre_duenio: None,
        apellido_duenio: Some("Perez".into()),
    };
    assert_eq!(
        serde_json::to_value(&dto).unwrap(),
        json!({
            "nombre_mascota": "Firu",
            "especie": "Perro",
            "raza": "Caniche",
            "nombre_duenio": null,
            "apellido_duenio": "Perez"
        })
    );
}

#[test]
fn caniches_filter_matches_case_insensitively_and_short_circuits_nulls() {
    let input = vec![
        Mascota {
            id: Some(1),
            nombre: Some("Lulu".into()),
            especie: Some("PeRrO".into()),
            raza: Some("cAnIcHe".into()),
            ..Default::default()
        },
        Mascota {
            id: Some(2),
            nombre: Some("Michi".into()),
            especie: Some("Gato".into()),
            raza: None, // must NOT trigger NPE because especie != perro
            ..Default::default()
        },
    ];
    let res = filter_caniches(input, true, "/mascotas/traer-caniches", false).unwrap();
    assert_eq!(res.len(), 1);
    assert_eq!(res[0].id, Some(1));
}

#[test]
fn caniches_filter_null_behavior_strict_vs_clean() {
    let null_especie = vec![Mascota {
        id: Some(1),
        especie: None,
        raza: Some("Caniche".into()),
        ..Default::default()
    }];
    assert!(matches!(
        filter_caniches(null_especie.clone(), true, "/p", false),
        Err(AppError::Internal { .. })
    ));
    assert!(filter_caniches(null_especie, false, "/p", false)
        .unwrap()
        .is_empty());

    let null_raza_for_dog = vec![Mascota {
        id: Some(2),
        especie: Some("Perro".into()),
        raza: None,
        ..Default::default()
    }];
    assert!(matches!(
        filter_caniches(null_raza_for_dog.clone(), true, "/p", false),
        Err(AppError::Internal { .. })
    ));
    assert!(filter_caniches(null_raza_for_dog, false, "/p", false)
        .unwrap()
        .is_empty());
}

#[test]
fn dto_builder_handles_null_owner_strict_vs_clean() {
    let pets = vec![Mascota {
        id: Some(1),
        nombre: Some("Toby".into()),
        especie: Some("Perro".into()),
        raza: Some("Beagle".into()),
        color: Some("Cafe".into()),
        duenio: None,
    }];
    assert!(matches!(
        build_masco_duenios(pets.clone(), true, "/mascotas/traer-duenios", false),
        Err(AppError::Internal { .. })
    ));
    let clean = build_masco_duenios(pets, false, "/mascotas/traer-duenios", false).unwrap();
    assert_eq!(clean.len(), 1);
    assert_eq!(clean[0].nombre_mascota.as_deref(), Some("Toby"));
    assert_eq!(clean[0].nombre_duenio, None);
    assert_eq!(clean[0].apellido_duenio, None);
}

#[test]
fn sequence_block_allocator_matches_hibernate_6_pooled_50() {
    assert_eq!(ALLOCATION_SIZE, 50);

    // Fresh table seeded with next_val = 1: first block is [1, 1], DB -> 51
    let mut b1 = compute_block(1).unwrap();
    assert_eq!(b1.next_id, 1);
    assert_eq!(b1.hi, 1);
    assert_eq!(b1.next_db_val, 51);
    assert_eq!(b1.take(), Some(1));
    assert_eq!(b1.take(), None);

    // Second block reads 51: grants [2, 51], DB -> 101
    let mut b2 = compute_block(b1.next_db_val).unwrap();
    assert_eq!(b2.next_id, 2);
    assert_eq!(b2.hi, 51);
    assert_eq!(b2.next_db_val, 101);
    let ids_b2: Vec<i64> = std::iter::from_fn(|| b2.take()).collect();
    assert_eq!(ids_b2.len(), 50);
    assert_eq!(ids_b2.first(), Some(&2));
    assert_eq!(ids_b2.last(), Some(&51));

    // Third block reads 101: grants [52, 101], DB -> 151
    let b3 = compute_block(b2.next_db_val).unwrap();
    assert_eq!(b3.next_id, 52);
    assert_eq!(b3.hi, 101);
    assert_eq!(b3.next_db_val, 151);

    // Clamps small non-1 values so IDs are never negative
    let small = compute_block(10).unwrap();
    assert_eq!(small.next_id, 1);
    assert_eq!(small.hi, 10);
    assert_eq!(small.next_db_val, 60);

    // Rejects invalid values < 1
    assert!(compute_block(0).is_err());
    assert!(compute_block(-5).is_err());
}

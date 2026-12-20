-- INFERRED Hibernate 6.4.4.Final MySQL 8.0 schema for clinica_veterinaria.
-- Derived from JPA annotations in Duenio.java and Mascota.java with:
--   - org.hibernate.dialect.MySQLDialect
--   - spring.jpa.hibernate.ddl-auto=update
--   - @GeneratedValue(strategy = GenerationType.SEQUENCE) (default allocationSize = 50)
--   - @OneToOne @JoinColumn(name = "id_duenio", referencedColumnName = "id_duenio")
--
-- IMPORTANT: Compare this file against `SHOW CREATE TABLE` from a running Java
-- instance in Phase 0 before declaring the schema frozen.

CREATE TABLE IF NOT EXISTS duenio (
    id_duenio BIGINT NOT NULL,
    apellido  VARCHAR(255) NULL,
    celular   VARCHAR(255) NULL,
    dni       VARCHAR(255) NULL,
    nombre    VARCHAR(255) NULL,
    PRIMARY KEY (id_duenio)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE IF NOT EXISTS mascota (
    id        BIGINT NOT NULL,
    color     VARCHAR(255) NULL,
    especie   VARCHAR(255) NULL,
    nombre    VARCHAR(255) NULL,
    raza      VARCHAR(255) NULL,
    id_duenio BIGINT NULL,
    PRIMARY KEY (id),
    UNIQUE KEY uk_mascota_id_duenio (id_duenio),
    CONSTRAINT fk_mascota_duenio
        FOREIGN KEY (id_duenio) REFERENCES duenio (id_duenio)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

-- Hibernate 6 pooled sequence tables (next_val stores the block upper bound, NOT next id).
CREATE TABLE IF NOT EXISTS duenio_seq (
    next_val BIGINT NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE IF NOT EXISTS mascota_seq (
    next_val BIGINT NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

-- Seed each sequence table exactly once with next_val = 1.
INSERT INTO duenio_seq (next_val)
SELECT 1 WHERE NOT EXISTS (SELECT 1 FROM duenio_seq);

INSERT INTO mascota_seq (next_val)
SELECT 1 WHERE NOT EXISTS (SELECT 1 FROM mascota_seq);

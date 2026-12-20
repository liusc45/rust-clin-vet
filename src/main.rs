#![forbid(unsafe_code)]

use std::net::SocketAddr;
use std::sync::Arc;

use rust_clin_vet::app::build_router;
use rust_clin_vet::config::Config;
use rust_clin_vet::db::create_pool;
use rust_clin_vet::repositories::{ClinicRepository, InMemoryRepository, MysqlRepository};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let config = match Config::from_env() {
        Ok(cfg) => cfg,
        Err(err) => {
            tracing::error!(error = %err, "failed to load configuration");
            std::process::exit(1);
        }
    };

    tracing::info!(
        port = config.port,
        strict_parity = config.strict_parity,
        max_connections = config.db_max_connections,
        demo_mode = config.demo_mode,
        "starting rust-clin-vet"
    );

    let repo: Arc<dyn ClinicRepository> = if config.demo_mode {
        demo_repo().await
    } else {
        mysql_repo(&config).await
    };

    let app = build_router(repo, config.strict_parity);
    let host = if config.demo_mode {
        [127, 0, 0, 1]
    } else {
        [0, 0, 0, 0]
    };
    let addr = SocketAddr::from((host, config.port));

    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(listener) => listener,
        Err(err) => {
            tracing::error!(addr = %addr, error = %err, "failed to bind TCP listener");
            std::process::exit(1);
        }
    };

    tracing::info!(addr = %addr, "listening");

    if let Err(err) = axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
    {
        tracing::error!(error = %err, "server exited with error");
        std::process::exit(1);
    }
}

/// Demo mode (`DEMO_MODE=true` or `--demo`): seeded in-memory repository, no MySQL required.
async fn demo_repo() -> Arc<dyn ClinicRepository> {
    let repo = InMemoryRepository::new();
    match repo.seed_demo_data().await {
        Ok((owners, pets)) => {
            tracing::info!(
                owners,
                pets,
                "demo mode: in-memory repository seeded (MySQL not used)"
            );
            Arc::new(repo)
        }
        Err(err) => {
            tracing::error!(error = %err, "failed to seed demo dataset");
            std::process::exit(1);
        }
    }
}

/// Normal mode: MySQL is required and the repository is backed by the SQLx pool.
async fn mysql_repo(config: &Config) -> Arc<dyn ClinicRepository> {
    let pool = match create_pool(config).await {
        Ok(pool) => pool,
        Err(err) => {
            tracing::error!(error = %err, "failed to connect to MySQL");
            std::process::exit(1);
        }
    };

    match MysqlRepository::new(pool).await {
        Ok(repo) => Arc::new(repo),
        Err(err) => {
            tracing::error!(error = %err, "failed to initialize repository");
            std::process::exit(1);
        }
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("shutdown signal received");
}

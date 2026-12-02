#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::{Context, Result};
use bk_server::auth::BoundedArgon2Hasher;
use bk_server::build_router;
use bk_server::config::AppConfig;
use bk_server::db::{connect_pool, verify_rls_role};
use bk_server::realtime::{EventBus, run_pg_listener_loop};
use bk_server::seed::run_seed;
use bk_server::state::AppState;
use serde_json::Value;
use tokio::net::TcpListener;
use tokio::sync::watch;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<()> {
    init_tracing();

    let args: Vec<String> = std::env::args().skip(1).collect();
    let config = AppConfig::from_env()?;

    // CLI mode: `bkspace-server --seed [data/hust_seed.json]`
    if let Some(pos) = args.iter().position(|a| a == "--seed") {
        let seed_path = args
            .get(pos + 1)
            .map(PathBuf::from)
            .unwrap_or_else(|| config.data_dir.join("hust_seed.json"));
        let pool = connect_pool(&config.database_url, 8)
            .await
            .context("Failed to connect to PostgreSQL for seeding")?;
        verify_rls_role(&pool).await?;
        run_seed(&pool, &config, &seed_path).await?;
        return Ok(());
    }

    // Server mode
    let pool = connect_pool(&config.database_url, config.max_db_connections)
        .await
        .context("Failed to connect to PostgreSQL pool")?;
    verify_rls_role(&pool).await?;

    let vault_cipher = config.build_vault_cipher()?;
    let audit_signer = config.build_audit_signer()?;
    let hasher = BoundedArgon2Hasher::new(19_456, 2, 1, 6)?;
    let event_bus = EventBus::new(512);

    // Load self-contained HUST campus GeoJSON into memory
    let geojson_path = config.data_dir.join("hust_campus_map.geojson");
    let base_geojson: Option<Value> = match tokio::fs::read_to_string(&geojson_path).await {
        Ok(raw) => match serde_json::from_str::<Value>(&raw) {
            Ok(v) => {
                tracing::info!(path = %geojson_path.display(), "Loaded HUST campus GeoJSON");
                Some(v)
            }
            Err(err) => {
                tracing::warn!(error = %err, "Failed to parse hust_campus_map.geojson");
                None
            }
        },
        Err(err) => {
            tracing::warn!(path = %geojson_path.display(), error = %err, "Campus GeoJSON not found");
            None
        }
    };

    let (shutdown_tx, shutdown_rx) = watch::channel(false);

    // Spawn PostgreSQL LISTEN bkspace_events relay
    let listener_pool = pool.clone();
    let listener_bus = event_bus.clone();
    let listener_handle = tokio::spawn(async move {
        run_pg_listener_loop(listener_pool, listener_bus, shutdown_rx).await;
    });

    let bind_addr = config.bind_addr.clone();
    let state = AppState::new(
        pool,
        config,
        vault_cipher,
        audit_signer,
        hasher,
        event_bus,
        base_geojson,
    );

    let router = build_router(state);
    let listener = TcpListener::bind(&bind_addr)
        .await
        .with_context(|| format!("Failed to bind TCP listener on {bind_addr}"))?;

    tracing::info!(bind_addr = %bind_addr, "OUFM HTTP/SSE server listening");

    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        let _ = tokio::signal::ctrl_c().await;
        tracing::info!("Shutdown signal received; draining connections");
        let _ = shutdown_tx.send(true);
    })
    .await
    .context("Axum server error")?;

    let _ = listener_handle.await;
    Ok(())
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("bk_server=info,tower_http=info,sqlx=warn"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .json()
        .with_current_span(false)
        .try_init();
}

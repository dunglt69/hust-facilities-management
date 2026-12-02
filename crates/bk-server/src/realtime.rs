use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use sqlx::postgres::PgListener;
use tokio::sync::{broadcast, watch};
use uuid::Uuid;

pub const PG_NOTIFY_CHANNEL: &str = "bkspace_events";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CampusNotifyEvent {
    pub table: String,
    pub op: String,
    pub id: Option<String>,
    pub status: Option<String>,
    pub room_id: Option<String>,
    pub building_id: Option<String>,
    pub lab_id: Option<String>,
    pub ts: String,
}

#[derive(Debug, Clone)]
pub struct BroadcastEvent {
    pub seq: u64,
    pub raw_json: String,
    pub table: String,
}

#[derive(Debug, Clone)]
pub enum RevocationSignal {
    Session(Uuid),
}

#[derive(Debug, Clone)]
pub struct EventBus {
    tx: broadcast::Sender<BroadcastEvent>,
    revocation_tx: broadcast::Sender<RevocationSignal>,
    seq_counter: Arc<AtomicU64>,
}

impl EventBus {
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        let (tx, _) = broadcast::channel(capacity.max(64));
        let (revocation_tx, _) = broadcast::channel(256);
        Self {
            tx,
            revocation_tx,
            seq_counter: Arc::new(AtomicU64::new(1)),
        }
    }

    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<BroadcastEvent> {
        self.tx.subscribe()
    }

    #[must_use]
    pub fn subscribe_revocations(&self) -> broadcast::Receiver<RevocationSignal> {
        self.revocation_tx.subscribe()
    }

    pub fn publish_raw(&self, raw_json: String, table: String) {
        let seq = self.seq_counter.fetch_add(1, Ordering::Relaxed);
        let _ = self.tx.send(BroadcastEvent {
            seq,
            raw_json,
            table,
        });
    }

    pub fn revoke_session(&self, session_id: Uuid) {
        let _ = self
            .revocation_tx
            .send(RevocationSignal::Session(session_id));
    }
}

/// Resilient PostgreSQL `LISTEN bkspace_events` loop that forwards every trigger
/// notification into the in-process broadcast bus for authenticated SSE clients.
pub async fn run_pg_listener_loop(
    pool: PgPool,
    bus: EventBus,
    mut shutdown: watch::Receiver<bool>,
) {
    let mut backoff_ms = 250_u64;
    loop {
        if *shutdown.borrow() {
            return;
        }
        match PgListener::connect_with(&pool).await {
            Ok(mut listener) => {
                if let Err(err) = listener.listen(PG_NOTIFY_CHANNEL).await {
                    tracing::warn!(error = %err, channel = PG_NOTIFY_CHANNEL, "Failed to LISTEN on PostgreSQL notification channel");
                } else {
                    tracing::info!(
                        channel = PG_NOTIFY_CHANNEL,
                        "PostgreSQL LISTEN notification channel connected"
                    );
                    backoff_ms = 250;
                    loop {
                        tokio::select! {
                            _ = shutdown.changed() => {
                                if *shutdown.borrow() {
                                    return;
                                }
                            }
                            msg = listener.recv() => {
                                match msg {
                                    Ok(notification) => {
                                        let payload = notification.payload().to_owned();
                                        let table = serde_json::from_str::<CampusNotifyEvent>(&payload)
                                            .map(|e| e.table)
                                            .unwrap_or_else(|_| "unknown".to_owned());
                                        bus.publish_raw(payload, table);
                                    }
                                    Err(err) => {
                                        tracing::warn!(error = %err, "PgListener recv error; reconnecting");
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Err(err) => {
                tracing::warn!(error = %err, backoff_ms, "PgListener connect failed; retrying");
            }
        }

        tokio::select! {
            _ = shutdown.changed() => {
                if *shutdown.borrow() {
                    return;
                }
            }
            () = tokio::time::sleep(Duration::from_millis(backoff_ms)) => {
                backoff_ms = (backoff_ms * 2).min(10_000);
            }
        }
    }
}

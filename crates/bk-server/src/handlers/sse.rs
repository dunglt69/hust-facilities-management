use std::convert::Infallible;
use std::time::Duration;

use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::stream::Stream;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::{BroadcastStream, ReceiverStream};

use crate::error::ApiError;
use crate::middleware::AuthenticatedUser;
use crate::realtime::RevocationSignal;
use crate::state::AppState;

/// `GET /api/v1/events/stream` — Authenticated Server-Sent Events relaying PostgreSQL
/// `LISTEN bkspace_events` notifications with 20s heartbeat comments (`: ping`).
pub async fn events_stream(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    headers: HeaderMap,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiError> {
    let guard = state.sse_tracker.try_acquire(auth.user_id).ok_or_else(|| {
        ApiError::rate_limited(
            "Đã đạt giới hạn kết nối sự kiện thời gian thực cho tài khoản này.",
            5,
        )
    })?;

    let last_event_id: u64 = headers
        .get("last-event-id")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(0);

    let session_id = auth.session_id;
    let mut event_rx = BroadcastStream::new(state.event_bus.subscribe());
    let mut rev_rx = state.event_bus.subscribe_revocations();

    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Event, Infallible>>(64);
    tokio::spawn(async move {
        let _conn_guard = guard;

        let init = Event::default().event("connected").data(
            serde_json::json!({
                "status": "connected",
                "last_event_id": last_event_id
            })
            .to_string(),
        );
        if tx.send(Ok(init)).await.is_err() {
            return;
        }

        loop {
            tokio::select! {
                _ = tx.closed() => break,
                rev = rev_rx.recv() => {
                    match rev {
                        Ok(RevocationSignal::Session(sid)) if sid == session_id => {
                            let _ = tx.send(Ok(Event::default().event("revoked").data("{\"reason\":\"session_revoked\"}"))).await;
                            break;
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                        _ => {}
                    }
                }
                maybe_ev = event_rx.next() => {
                    match maybe_ev {
                        Some(Ok(ev)) => {
                            if ev.seq <= last_event_id {
                                continue;
                            }
                            let frame = Event::default()
                                .id(ev.seq.to_string())
                                .event("bkspace_event")
                                .data(ev.raw_json);
                            if tx.send(Ok(frame)).await.is_err() {
                                break;
                            }
                        }
                        Some(Err(_lagged)) => {
                            let frame = Event::default()
                                .event("bkspace_event")
                                .data("{\"table\":\"resync\",\"op\":\"RESYNC\"}");
                            if tx.send(Ok(frame)).await.is_err() {
                                break;
                            }
                        }
                        None => break,
                    }
                }
            }
        }
    });

    Ok(Sse::new(ReceiverStream::new(rx)).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(20))
            .text("ping"),
    ))
}

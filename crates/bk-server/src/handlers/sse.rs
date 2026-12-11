use std::convert::Infallible;
use std::time::Duration;

use axum::extract::State;
use axum::response::sse::{Event, Sse};
use futures_util::stream::{self, Stream, StreamExt};
use sqlx::PgPool;
use time::OffsetDateTime;
use tokio::sync::{broadcast, watch};
use tokio::time::{Instant, Interval, MissedTickBehavior, interval_at, sleep_until, timeout_at};
use uuid::Uuid;

use crate::error::ApiError;
use crate::middleware::AuthenticatedUser;
use crate::state::{AppState, SseConnectionGuard};

const REFRESH_INTERVAL: Duration = Duration::from_secs(20);
const SESSION_CHECK_TIMEOUT: Duration = Duration::from_secs(2);

struct SessionStream {
    _connection: SseConnectionGuard,
    pool: PgPool,
    session_id: Uuid,
    user_id: Uuid,
    deadline: Instant,
    refresh: Interval,
    revocations: broadcast::Receiver<Uuid>,
    shutdown: watch::Receiver<bool>,
    revoked: bool,
}

impl SessionStream {
    async fn next_frame(&mut self) -> Option<Event> {
        if self.revoked || *self.shutdown.borrow() {
            return None;
        }
        loop {
            tokio::select! {
                biased;
                _ = self.shutdown.changed() => return None,
                _ = sleep_until(self.deadline) => return Some(self.revoke()),
                signal = self.revocations.recv() => match signal {
                    Ok(id) if id == self.session_id => return Some(self.revoke()),
                    Ok(_) => {},
                    Err(_) => return None,
                },
                _ = self.refresh.tick() => {
                    let active = timeout_at(
                        self.deadline.min(Instant::now() + SESSION_CHECK_TIMEOUT),
                        sqlx::query_scalar::<_, bool>(
                            "SELECT EXISTS (SELECT 1 FROM public.user_sessions s \
                             JOIN public.users u ON u.id = s.user_id \
                             WHERE s.id = $1 AND s.user_id = $2 AND u.is_active \
                               AND s.revoked_at IS NULL AND s.expires_at > CURRENT_TIMESTAMP)",
                        )
                        .bind(self.session_id)
                        .bind(self.user_id)
                        .fetch_one(&self.pool),
                    )
                    .await;
                    match active {
                        Ok(Ok(true)) if Instant::now() < self.deadline => {
                            return Some(Event::default()
                                .event("bkspace_event")
                                .data(r#"{"table":"resync","op":"RESYNC"}"#));
                        }
                        Ok(Ok(_)) => return Some(self.revoke()),
                        // Fail closed on errors. EventSource can reconnect after the database recovers.
                        _ => return None,
                    }
                }
            }
        }
    }

    fn revoke(&mut self) -> Event {
        self.revoked = true;
        Event::default()
            .event("revoked")
            .data(r#"{"reason":"session_invalid"}"#)
    }
}

/// Authenticated refresh signals on a fixed cadence, independent of database changes.
/// Each client fetches data through the ordinary, authorization-checked endpoints.
pub async fn events_stream(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiError> {
    let guard = state.sse_tracker.try_acquire(auth.user_id).ok_or_else(|| {
        ApiError::rate_limited(
            "Đã đạt giới hạn kết nối sự kiện thời gian thực cho tài khoản này.",
            5,
        )
    })?;
    let remaining = Duration::try_from(auth.session_expires_at - OffsetDateTime::now_utc())
        .ok()
        .filter(|remaining| !remaining.is_zero())
        .ok_or_else(|| ApiError::unauthorized("unauthenticated", "Phiên đăng nhập đã hết hạn."))?;
    let now = Instant::now();
    let mut refresh = interval_at(now + REFRESH_INTERVAL, REFRESH_INTERVAL);
    refresh.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let session = SessionStream {
        _connection: guard,
        pool: state.pool,
        session_id: auth.session_id,
        user_id: auth.user_id,
        deadline: now + remaining,
        refresh,
        revocations: state.event_bus.subscribe_revocations(),
        shutdown: state.event_bus.subscribe_shutdown(),
        revoked: false,
    };
    let initial = stream::once(async { Ok(Event::default().event("connected").data("{}")) });
    let frames = stream::unfold(session, |mut session| async {
        let event = session.next_frame().await?;
        Some((Ok(event), session))
    });
    Ok(Sse::new(initial.chain(frames)))
}

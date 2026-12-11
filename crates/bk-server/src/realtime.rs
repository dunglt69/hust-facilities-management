use tokio::sync::{broadcast, watch};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct EventBus {
    session_revocations: broadcast::Sender<Uuid>,
    shutdown: watch::Sender<bool>,
}

impl EventBus {
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        let (session_revocations, _) = broadcast::channel(capacity.max(64));
        let (shutdown, _) = watch::channel(false);
        Self {
            session_revocations,
            shutdown,
        }
    }

    #[must_use]
    pub fn subscribe_revocations(&self) -> broadcast::Receiver<Uuid> {
        self.session_revocations.subscribe()
    }

    #[must_use]
    pub fn subscribe_shutdown(&self) -> watch::Receiver<bool> {
        self.shutdown.subscribe()
    }

    pub fn revoke_session(&self, session_id: Uuid) {
        let _ = self.session_revocations.send(session_id);
    }

    pub fn shutdown(&self) {
        self.shutdown.send_replace(true);
    }
}

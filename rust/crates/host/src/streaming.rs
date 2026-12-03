use crate::{pairing::Credentials, storage::FileStore};
use std::sync::{Arc, Mutex};
use tapmypc_core::{
    pairing::Pairing,
    streaming::{Cancellation, Lease, StreamingError},
};
use tokio::sync::watch;
use uuid::Uuid;

#[derive(Clone)]
pub struct Stop(pub watch::Receiver<bool>);
pub struct Scope(watch::Sender<bool>);
pub fn scope() -> (Scope, Stop) {
    let (tx, rx) = watch::channel(false);
    (Scope(tx), Stop(rx))
}
impl Drop for Scope {
    fn drop(&mut self) {
        self.0.send_replace(true);
    }
}
pub async fn stopped(mut stop: Stop) {
    loop {
        if *stop.0.borrow() {
            return;
        }
        if stop.0.changed().await.is_err() {
            return;
        }
    }
}
#[derive(Clone, Copy)]
enum Kind {
    Viewer,
    Audio,
}
pub struct SessionGuard {
    kind: Kind,
    pairing: Arc<Mutex<Pairing<FileStore>>>,
    lease: Lease,
    pub stopped: Stop,
    pub name: String,
}
impl SessionGuard {
    pub async fn viewer(credentials: &Credentials, client: Uuid) -> Result<Self, StreamingError> {
        Self::reserve(credentials, client, Kind::Viewer).await
    }
    pub async fn audio(credentials: &Credentials, client: Uuid) -> Result<Self, StreamingError> {
        Self::reserve(credentials, client, Kind::Audio).await
    }
    async fn reserve(
        credentials: &Credentials,
        client: Uuid,
        kind: Kind,
    ) -> Result<Self, StreamingError> {
        let Credentials::Paired(pairing) = credentials else {
            return Err(StreamingError::Unauthorized);
        };
        let pairing = pairing.clone();
        tokio::task::spawn_blocking(move || {
            let (tx, rx) = watch::channel(false);
            let cancel = Cancellation::new(move || {
                tx.send_replace(true);
            });
            let mut state = pairing.lock().map_err(|_| StreamingError::Storage)?;
            let lease = match kind {
                Kind::Viewer => state.begin_viewer(client, cancel)?,
                Kind::Audio => state.begin_audio(client, cancel)?,
            };
            let name = state
                .clients()
                .into_iter()
                .find(|d| d.id == client)
                .map(|d| d.name)
                .unwrap_or_else(|| "Paired phone".into());
            drop(state);
            // Build the guard on the worker: canceled awaits still drop/release its result.
            Ok(Self {
                kind,
                pairing,
                lease,
                stopped: Stop(rx),
                name,
            })
        })
        .await
        .map_err(|_| StreamingError::Storage)?
    }
    pub async fn ready(&self) -> bool {
        let pairing = self.pairing.clone();
        let id = self.lease.id;
        tokio::task::spawn_blocking(move || {
            pairing
                .lock()
                .map(|mut p| p.mark_viewer_ready(id))
                .unwrap_or(false)
        })
        .await
        .unwrap_or(false)
    }
}
impl Drop for SessionGuard {
    fn drop(&mut self) {
        let mut pairing = self.pairing.lock().unwrap_or_else(|e| e.into_inner());
        match self.kind {
            Kind::Viewer => pairing.end_viewer(self.lease.id),
            Kind::Audio => pairing.end_audio(self.lease.id),
        }
    }
}
impl Credentials {
    pub async fn streaming_permissions(&self, client: Uuid) -> (bool, bool) {
        let Self::Paired(pairing) = self else {
            return (false, false);
        };
        let pairing = pairing.clone();
        tokio::task::spawn_blocking(move || {
            pairing
                .lock()
                .map(|p| p.viewer_allowed(client))
                .unwrap_or_default()
        })
        .await
        .unwrap_or_default()
    }
}

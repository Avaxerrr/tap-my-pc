//! Runtime-only viewer ownership. No capture, transport, or persisted session state.
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use uuid::Uuid;

#[derive(Clone)]
pub struct Cancellation(Arc<CancelState>);
struct CancelState {
    canceled: AtomicBool,
    signal: Box<dyn Fn() + Send + Sync>,
}
impl Cancellation {
    pub fn new(signal: impl Fn() + Send + Sync + 'static) -> Self {
        Self(Arc::new(CancelState {
            canceled: AtomicBool::new(false),
            signal: Box::new(signal),
        }))
    }
    pub fn is_canceled(&self) -> bool {
        self.0.canceled.load(Ordering::Acquire)
    }
    pub fn cancel(&self) {
        if !self.0.canceled.swap(true, Ordering::AcqRel) {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (self.0.signal)()));
        }
    }
}
#[derive(Clone)]
pub struct Lease {
    pub id: Uuid,
    pub client: Uuid,
    pub cancellation: Cancellation,
}
#[derive(Debug, PartialEq)]
pub enum StreamingError {
    Unauthorized,
    Busy,
    ViewerRequired,
    Storage,
}
#[derive(Default)]
pub struct Sessions {
    viewer: Option<Viewer>,
}
struct Viewer {
    lease: Lease,
    ready: bool,
    audio: Option<Lease>,
}
impl Sessions {
    pub fn begin_viewer(
        &mut self,
        client: Uuid,
        allowed: bool,
        cancellation: Cancellation,
    ) -> Result<Lease, StreamingError> {
        if !allowed {
            return Err(StreamingError::Unauthorized);
        }
        if self.viewer.is_some() {
            return Err(StreamingError::Busy);
        }
        let lease = Lease {
            id: Uuid::new_v4(),
            client,
            cancellation,
        };
        self.viewer = Some(Viewer {
            lease: lease.clone(),
            ready: false,
            audio: None,
        });
        Ok(lease)
    }
    pub fn begin_audio(
        &mut self,
        client: Uuid,
        allowed: bool,
        cancellation: Cancellation,
    ) -> Result<Lease, StreamingError> {
        if !allowed {
            return Err(StreamingError::Unauthorized);
        }
        let viewer = self
            .viewer
            .as_mut()
            .filter(|v| v.lease.client == client && v.ready && !v.lease.cancellation.is_canceled())
            .ok_or(StreamingError::ViewerRequired)?;
        if viewer.audio.is_some() {
            return Err(StreamingError::Busy);
        }
        let lease = Lease {
            id: Uuid::new_v4(),
            client,
            cancellation,
        };
        viewer.audio = Some(lease.clone());
        Ok(lease)
    }
    pub fn mark_ready(&mut self, id: Uuid) -> bool {
        if let Some(viewer) = &mut self.viewer
            && viewer.lease.id == id
            && !viewer.ready
            && !viewer.lease.cancellation.is_canceled()
        {
            viewer.ready = true;
            return true;
        }
        false
    }
    pub fn ready_client(&self) -> Option<Uuid> {
        self.viewer
            .as_ref()
            .filter(|v| v.ready && !v.lease.cancellation.is_canceled())
            .map(|v| v.lease.client)
    }
    pub fn end_viewer(&mut self, id: Uuid) {
        if self.viewer.as_ref().is_some_and(|v| v.lease.id == id) {
            let viewer = self.viewer.take().unwrap();
            viewer.lease.cancellation.cancel();
            if let Some(audio) = viewer.audio {
                audio.cancellation.cancel();
            }
        }
    }
    pub fn end_audio(&mut self, id: Uuid) {
        if let Some(viewer) = &mut self.viewer
            && viewer.audio.as_ref().is_some_and(|a| a.id == id)
        {
            viewer.audio.take().unwrap().cancellation.cancel();
        }
    }
    pub fn reconcile(&self, permissions: impl Fn(Uuid) -> (bool, bool)) {
        if let Some(viewer) = &self.viewer {
            let (desktop, audio) = permissions(viewer.lease.client);
            if !desktop {
                viewer.lease.cancellation.cancel();
            }
            if (!desktop || !audio)
                && let Some(audio) = &viewer.audio
            {
                audio.cancellation.cancel();
            }
        }
    }
}
impl Drop for Sessions {
    fn drop(&mut self) {
        if let Some(viewer) = &self.viewer {
            self.end_viewer(viewer.lease.id);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn cancel() -> Cancellation {
        Cancellation::new(|| {})
    }
    #[test]
    fn ownership_readiness_and_stale_release_protect_other_clients() {
        let (one, two) = (Uuid::new_v4(), Uuid::new_v4());
        let mut sessions = Sessions::default();
        assert!(matches!(
            sessions.begin_viewer(one, false, cancel()),
            Err(StreamingError::Unauthorized)
        ));
        let viewer = sessions.begin_viewer(one, true, cancel()).unwrap();
        assert!(matches!(
            sessions.begin_viewer(two, true, cancel()),
            Err(StreamingError::Busy)
        ));
        assert!(matches!(
            sessions.begin_audio(one, true, cancel()),
            Err(StreamingError::ViewerRequired)
        ));
        assert!(!sessions.mark_ready(Uuid::new_v4()));
        assert!(sessions.mark_ready(viewer.id));
        assert!(!sessions.mark_ready(viewer.id));
        assert!(matches!(
            sessions.begin_audio(two, true, cancel()),
            Err(StreamingError::ViewerRequired)
        ));
        let audio = sessions.begin_audio(one, true, cancel()).unwrap();
        assert!(matches!(
            sessions.begin_audio(one, true, cancel()),
            Err(StreamingError::Busy)
        ));
        sessions.reconcile(|_| (true, false));
        assert!(audio.cancellation.is_canceled());
        assert!(!viewer.cancellation.is_canceled());
        sessions.end_audio(audio.id);
        sessions.end_viewer(viewer.id);
        assert!(viewer.cancellation.is_canceled());
        let next = sessions.begin_viewer(two, true, cancel()).unwrap();
        sessions.end_viewer(viewer.id);
        assert!(!next.cancellation.is_canceled());
        drop(sessions);
        assert!(next.cancellation.is_canceled());
    }
}

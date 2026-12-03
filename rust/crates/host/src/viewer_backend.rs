//! On-demand inventory of the managed viewer backend. No idle service polling.
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;

#[derive(Clone, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CaptureSettings {
    pub max_fps: i32,
    pub keep_wallpaper: bool,
}
#[derive(Clone, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub installed: bool,
    pub running: bool,
    pub service_state: String,
    pub version: Option<String>,
    pub listener: Option<String>,
    pub capture_settings: CaptureSettings,
    pub has_local_listener: bool,
    pub configured: bool,
}
impl Default for Status {
    fn default() -> Self {
        Self {
            installed: false,
            running: false,
            service_state: "Not installed".into(),
            version: None,
            listener: None,
            capture_settings: CaptureSettings {
                max_fps: 25,
                keep_wallpaper: true,
            },
            has_local_listener: false,
            configured: false,
        }
    }
}
#[derive(Clone)]
pub struct Backend(Arc<Inner>);
struct Inner {
    mode: Mode,
    cache: Mutex<Cache>,
    permit: Arc<Semaphore>,
}
enum Mode {
    Fixture(Option<u16>),
    Probe(Arc<dyn Fn() -> Result<Status, String> + Send + Sync>),
}
#[derive(Default)]
struct Cache {
    checked: Option<Instant>,
    status: Option<Status>,
    revision: u64,
}
pub struct Availability {
    pub supported: bool,
    pub revision: u64,
}
impl Backend {
    pub fn changed(&self) {
        let mut cache = self.0.cache.lock().unwrap_or_else(|e| e.into_inner());
        cache.revision = cache.revision.wrapping_add(1);
    }
    pub fn fixture(port: Option<u16>) -> Self {
        Self::new(Mode::Fixture(port))
    }
    #[cfg(windows)]
    pub fn native() -> Self {
        Self::new(Mode::Probe(Arc::new(
            crate::platform::windows_remote_desktop::read,
        )))
    }
    fn new(mode: Mode) -> Self {
        Self(Arc::new(Inner {
            mode,
            cache: Mutex::new(Cache::default()),
            permit: Arc::new(Semaphore::new(1)),
        }))
    }
    pub async fn availability(&self) -> Availability {
        if let Mode::Fixture(port) = self.0.mode {
            return Availability {
                supported: port.is_some(),
                revision: 0,
            };
        }
        let status = self.inventory(false).await;
        let cache = self.0.cache.lock().unwrap_or_else(|e| e.into_inner());
        Availability {
            supported: status.is_ok_and(|s| s.configured),
            revision: cache.revision,
        }
    }
    /// Fresh ownership/configuration evidence is mandatory for every connection.
    pub async fn connection_port(&self) -> Result<u16, std::io::Error> {
        if let Mode::Fixture(port) = self.0.mode {
            return port.ok_or_else(|| std::io::Error::other("Viewer fixture unavailable"));
        }
        let status = self.inventory(true).await.map_err(std::io::Error::other)?;
        if status.configured && status.running && status.has_local_listener {
            Ok(5900)
        } else {
            Err(std::io::Error::other("Managed local viewer is unavailable"))
        }
    }
    pub async fn inventory(&self, fresh: bool) -> Result<Status, String> {
        let Mode::Probe(probe) = &self.0.mode else {
            return Err("Native service inventory unavailable in isolated fixtures".into());
        };
        let cached = || {
            let cache = self.0.cache.lock().unwrap_or_else(|e| e.into_inner());
            (!fresh
                && cache
                    .checked
                    .is_some_and(|t| t.elapsed() < Duration::from_secs(3)))
            .then(|| {
                cache
                    .status
                    .clone()
                    .ok_or_else(|| "Service inventory unavailable".to_owned())
            })
        };
        if let Some(result) = cached() {
            return result;
        }
        let work = async {
            let permit = self
                .0
                .permit
                .clone()
                .acquire_owned()
                .await
                .map_err(|_| "Service inventory stopped")?;
            if let Some(result) = cached() {
                return result;
            }
            let probe = probe.clone();
            let inner = self.0.clone();
            // The worker owns the permit even if its requester times out. WMI cannot be canceled.
            tokio::task::spawn_blocking(move || {
                let _permit = permit;
                let result = probe();
                let next = result.as_ref().ok().cloned();
                let mut cache = inner.cache.lock().unwrap_or_else(|e| e.into_inner());
                if cache.checked.is_some() && cache.status != next {
                    cache.revision = cache.revision.wrapping_add(1);
                }
                cache.status = next;
                cache.checked = Some(Instant::now());
                result
            })
            .await
            .map_err(|_| "Service inventory worker failed")?
        };
        tokio::time::timeout(Duration::from_secs(2), work)
            .await
            .map_err(|_| "Service inventory timed out")?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    #[tokio::test]
    async fn fresh_connections_require_ownership_and_changes_update_cached_capabilities() {
        let stage = Arc::new(AtomicUsize::new(0));
        let calls = Arc::new(AtomicUsize::new(0));
        let (observed, count) = (stage.clone(), calls.clone());
        let backend = Backend::new(Mode::Probe(Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
            let stage = observed.load(Ordering::SeqCst);
            if stage == 3 {
                return Err("Inventory denied".into());
            }
            Ok(Status {
                configured: stage != 0,
                running: stage != 0,
                has_local_listener: stage == 2,
                ..Status::default()
            })
        })));
        assert!(!backend.availability().await.supported);
        assert!(!backend.availability().await.supported);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        stage.store(1, Ordering::SeqCst);
        assert!(backend.connection_port().await.is_err());
        assert!(backend.availability().await.supported);
        assert_eq!(backend.availability().await.revision, 1);
        stage.store(2, Ordering::SeqCst);
        assert_eq!(backend.connection_port().await.unwrap(), 5900);
        assert_eq!(backend.availability().await.revision, 2);
        stage.store(3, Ordering::SeqCst);
        assert!(backend.connection_port().await.is_err());
        assert!(!backend.availability().await.supported);
        assert_eq!(backend.availability().await.revision, 3);
        assert_eq!(
            Backend::fixture(Some(12345))
                .connection_port()
                .await
                .unwrap(),
            12345
        );
        assert!(Backend::fixture(None).connection_port().await.is_err());
    }
}

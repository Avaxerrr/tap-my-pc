//! Local-only identity operations. Durable authority commits before live TLS metadata.
use crate::live_identity::{Live, Snapshot};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
#[derive(Clone)]
pub struct Controller {
    credentials: crate::pairing::Credentials,
    live: Live,
    slot: Arc<tokio::sync::Semaphore>,
    fixture_name: Option<String>,
}
enum Operation {
    Renew {
        force: bool,
    },
    Reset {
        expected: String,
        address: std::net::Ipv4Addr,
    },
}
struct Cancellation(Arc<AtomicBool>);
impl Drop for Cancellation {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}
impl Controller {
    pub fn new(
        credentials: crate::pairing::Credentials,
        live: Live,
        fixture_name: Option<String>,
    ) -> Self {
        Self {
            credentials,
            live,
            slot: Arc::new(tokio::sync::Semaphore::new(1)),
            fixture_name,
        }
    }
    pub async fn renew(&self, force: bool) -> Result<serde_json::Value, String> {
        self.perform(Operation::Renew { force }).await
    }
    pub async fn reset(
        &self,
        expected: String,
        address: std::net::Ipv4Addr,
    ) -> Result<serde_json::Value, String> {
        self.perform(Operation::Reset { expected, address }).await
    }
    async fn perform(&self, operation: Operation) -> Result<serde_json::Value, String> {
        let crate::pairing::Credentials::Paired(pairing) = self.credentials.clone() else {
            return Err("Persisted identity is unavailable in this fixture".into());
        };
        let permit = self
            .slot
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| "Identity controller stopped")?;
        let cancelled = Cancellation(Arc::new(AtomicBool::new(false)));
        let stopping = cancelled.0.clone();
        let live = self.live.clone();
        let fixture_name = self.fixture_name.clone();
        let result = tokio::task::spawn_blocking(move || {
            let _permit = permit; // Retain until the native operation actually ends.
            let mut pairing = pairing.lock().map_err(|_| "Identity state unavailable")?;
            let binding = pairing
                .identity()
                .map_err(|_| "Saved identity unavailable")?;
            if stopping.load(Ordering::Acquire) {
                return Err("Identity operation cancelled".into());
            }
            match operation {
                Operation::Renew { force } => {
                    if !crate::platform::windows_certificate::public_key_pin(&binding.certificate_ref).is_ok_and(|pin| pin.eq_ignore_ascii_case(&binding.key_pin)) {
                        return Err("Saved certificate is missing or belongs to another key; no renewal was attempted. Recover locally.".into());
                    }
                    if !force
                        && !crate::platform::windows_certificate::renewal_needed(
                            &binding.certificate_ref,
                        )
                        .map_err(|_| "Cannot inspect certificate validity")?
                    {
                        return Ok(serde_json::json!({"renewed":false,"identity":live.snapshot()}));
                    }
                    let pending = crate::platform::windows_certificate::prepare_renewal(
                        &binding.certificate_ref,
                    )
                    .map_err(|_| "Same-key renewal failed; saved identity retained")?;
                    let (tls, pin, fingerprint) =
                        crate::platform::windows_tls::load(&pending.thumbprint)
                            .map_err(|_| "Renewed certificate failed signing preflight")?;
                    if !pin.eq_ignore_ascii_case(&binding.key_pin) {
                        return Err("Renewal changed the PC key; publication refused".into());
                    }
                    let snapshot = Snapshot {
                        ready: true,
                        key_pin: pin,
                        certificate_thumbprint: pending.thumbprint.clone(),
                        fingerprint,
                    };
                    if stopping.load(Ordering::Acquire) {
                        return Err("Identity operation cancelled".into());
                    }
                    pairing
                        .renew_identity(tapmypc_core::identity::Binding {
                            key_pin: snapshot.key_pin.clone(),
                            certificate_ref: snapshot.certificate_thumbprint.clone(),
                        })
                        .map_err(|_| "Cannot save renewal; previous identity retained")?;
                    pending.commit();
                    live.publish(tls, snapshot.clone());
                    Ok(serde_json::json!({"renewed":true,"identity":snapshot}))
                }
                Operation::Reset { expected, address } => {
                    if !expected.eq_ignore_ascii_case(&binding.key_pin) {
                        return Err(
                            "PC identity changed. Refresh and review before confirming again."
                                .into(),
                        );
                    }
                    let pending = crate::platform::windows_identity_new::create(
                        address,
                        fixture_name.as_deref(),
                    )
                    .map_err(|_| "Cannot create new PC key; saved identity retained")?;
                    let (tls, pin, fingerprint) =
                        crate::platform::windows_tls::load(&pending.binding.certificate_ref)
                            .map_err(|_| "New identity failed signing preflight")?;
                    if pin != pending.binding.key_pin {
                        return Err("New identity pin mismatch".into());
                    }
                    let snapshot = Snapshot {
                        ready: true,
                        key_pin: pin,
                        certificate_thumbprint: pending.binding.certificate_ref.clone(),
                        fingerprint,
                    };
                    let key_name = pending.key_name.clone();
                    if stopping.load(Ordering::Acquire) {
                        return Err("Identity operation cancelled".into());
                    }
                    pairing
                        .reset_identity(pending.binding.clone())
                        .map_err(|_| "Cannot save reset; existing access retained")?;
                    pending.commit();
                    live.publish(tls, snapshot.clone());
                    Ok(serde_json::json!({"reset":true,"identity":snapshot,"keyName":key_name}))
                }
            }
        })
        .await
        .map_err(|_| "Identity worker failed")?;
        drop(cancelled);
        result
    }
}
pub struct Maintenance(tokio::task::JoinHandle<()>);
impl Maintenance {
    pub fn start(controller: Controller, activity: tapmypc_core::activity::ActivityFeed) -> Self {
        Self(tokio::spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(30 * 60));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            interval.tick().await; // Startup already preflighted/renewed the certificate.
            loop {
                interval.tick().await;
                if controller.renew(false).await.is_err() {
                    activity.publish(crate::controls::notice(
                        "Connection identity",
                        "Automatic certificate renewal failed. Open TapMyPC for local recovery."
                            .into(),
                        "Failed",
                    ));
                }
            }
        }))
    }
    pub async fn shutdown(mut self) {
        self.0.abort();
        let _ = (&mut self.0).await;
    }
}
impl Drop for Maintenance {
    fn drop(&mut self) {
        self.0.abort();
    }
}

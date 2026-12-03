//! Hot certificate selection and public identity metadata; no listener/timer restart.
use std::sync::{Arc, RwLock};
use tokio_rustls::rustls::{
    self,
    server::{ClientHello, ResolvesServerCert},
    sign::CertifiedKey,
};
#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub ready: bool,
    pub key_pin: String,
    pub certificate_thumbprint: String,
    pub fingerprint: String,
}
struct Generation {
    snapshot: Snapshot,
    resolver: Arc<dyn ResolvesServerCert>,
}
#[derive(Clone)]
pub struct Live {
    current: Arc<RwLock<Generation>>,
    changed: tokio::sync::watch::Sender<u64>,
}
impl Live {
    pub fn unavailable(
        snapshot: Snapshot,
    ) -> Result<(rustls::ServerConfig, Self), Box<dyn std::error::Error + Send + Sync>> {
        let mut config = rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()?
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(rustls::server::ResolvesServerCertUsingSni::new()));
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(Self::attach(config, snapshot))
    }
    pub fn attach(
        mut config: rustls::ServerConfig,
        snapshot: Snapshot,
    ) -> (rustls::ServerConfig, Self) {
        let (changed, _) = tokio::sync::watch::channel(0);
        let live = Self {
            current: Arc::new(RwLock::new(Generation {
                snapshot,
                resolver: config.cert_resolver.clone(),
            })),
            changed,
        };
        config.cert_resolver = Arc::new(Resolver(live.clone()));
        // A reset must not resume a TLS session authenticated with the old certificate.
        config.session_storage = Arc::new(rustls::server::NoServerSessionStorage {});
        config.send_tls13_tickets = 0;
        (config, live)
    }
    pub fn snapshot(&self) -> Snapshot {
        self.current
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .snapshot
            .clone()
    }
    pub fn subscribe(&self) -> tokio::sync::watch::Receiver<u64> {
        self.changed.subscribe()
    }
    pub fn publish(&self, config: rustls::ServerConfig, snapshot: Snapshot) {
        *self.current.write().unwrap_or_else(|e| e.into_inner()) = Generation {
            snapshot,
            resolver: config.cert_resolver,
        };
        self.changed.send_modify(|n| *n = n.wrapping_add(1));
    }
    pub fn cookie_name(&self, authority: &str) -> String {
        format!(
            "__Host-TapMyPC-{}-{}",
            &self.snapshot().key_pin[..24],
            authority.rsplit(':').next().unwrap_or("0")
        )
    }
}
struct Resolver(Live);
impl std::fmt::Debug for Resolver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TapMyPC certificate resolver")
    }
}
impl ResolvesServerCert for Resolver {
    fn resolve(&self, hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        let resolver = self
            .0
            .current
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .resolver
            .clone();
        resolver.resolve(hello)
    }
}

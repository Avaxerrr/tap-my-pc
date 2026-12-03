use serde::{Deserialize, Serialize};
use std::{
    net::{Ipv4Addr, SocketAddr},
    sync::{Arc, RwLock},
};
use tapmypc_core::networking::{NetworkAddress, WakeInfo};
use tokio::{sync::watch, task::JoinHandle};

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Options {
    #[serde(default)]
    pub bluetooth: bool,
    #[serde(default)]
    pub bluetooth_service: Option<uuid::Uuid>,
    pub enabled: bool,
    pub selected: String,
    pub port: u16,
    pub tailscale: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            bluetooth: false,
            bluetooth_service: None,
            enabled: false,
            selected: "auto".into(),
            port: 45832,
            tailscale: false,
        }
    }
}
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub local_address: Option<String>,
    pub tailscale_address: Option<String>,
    pub wake_on_lan: Option<WakeInfo>,
    pub local_adapter_kind: Option<String>,
    pub local_candidates: Vec<String>,
}
#[derive(Default)]
struct State {
    restart: bool,
    bluetooth: tapmypc_core::bluetooth::ConnectionInfo,
    snapshot: Snapshot,
    addresses: Vec<NetworkAddress>,
    grant: Option<String>,
}
#[derive(Clone)]
pub struct NetworkHandle {
    state: Arc<RwLock<State>>,
    options: watch::Sender<Options>,
}
impl Default for NetworkHandle {
    fn default() -> Self {
        let (options, _) = watch::channel(Options::default());
        Self {
            state: Default::default(),
            options,
        }
    }
}
impl NetworkHandle {
    /// Only the currently bound, freshly eligible LAN adapter may receive an allowance.
    pub async fn firewall_adapter(&self) -> Option<(NetworkAddress, u16)> {
        let options = self.options.borrow().clone();
        if !options.enabled {
            return None;
        }
        let (bound, grant) = {
            let state = self.state.read().unwrap_or_else(|e| e.into_inner());
            let bound = state
                .snapshot
                .local_address
                .as_deref()?
                .strip_prefix("https://")?
                .parse::<SocketAddr>()
                .ok()?;
            (bound, state.grant.clone())
        };
        tokio::task::spawn_blocking(move || {
            let addresses = crate::platform::windows_network::read().ok()?;
            let selected =
                tapmypc_core::networking::select(&options.selected, &addresses, grant.as_deref())
                    .ok()?;
            if selected.is_loopback() || bound.ip() != selected || bound.port() != options.port {
                return None;
            }
            addresses
                .into_iter()
                .find(|a| a.address == selected && !a.is_tailscale && a.eligible(grant.as_deref()))
                .map(|a| (a, options.port))
        })
        .await
        .ok()
        .flatten()
    }
    pub fn refresh(&self) {
        self.options.send_modify(|_| {});
    }
    pub fn resumed(&self) {
        self.state
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .restart = true;
        self.refresh();
    }
    /// Recheck LAN trust at the point of sending, including requests arriving via Tailscale.
    pub async fn wake_source(&self) -> Option<(SocketAddr, WakeInfo)> {
        let options = self.options.borrow().clone();
        if !options.enabled {
            return None;
        }
        let (source, grant) = {
            let state = self.state.read().unwrap_or_else(|e| e.into_inner());
            let source = state
                .snapshot
                .local_address
                .as_deref()?
                .strip_prefix("https://")?
                .parse::<SocketAddr>()
                .ok()?;
            (source, state.grant.clone())
        };
        tokio::task::spawn_blocking(move || {
            let addresses = crate::platform::windows_network::read().ok()?;
            let selected =
                tapmypc_core::networking::select(&options.selected, &addresses, grant.as_deref())
                    .ok()?;
            if source.ip() != selected || selected.is_loopback() {
                return None;
            }
            let adapter = addresses.into_iter().find(|a| {
                a.address == selected && !a.is_tailscale && a.eligible(grant.as_deref())
            })?;
            Some((source, adapter.wake_on_lan?))
        })
        .await
        .ok()
        .flatten()
    }
    pub fn bluetooth(&self) -> tapmypc_core::bluetooth::ConnectionInfo {
        self.state
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .bluetooth
            .clone()
    }
    pub fn snapshot(&self) -> Snapshot {
        self.state
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .snapshot
            .clone()
    }
    pub fn local_state(&self) -> serde_json::Value {
        let state = self.state.read().unwrap_or_else(|e| e.into_inner());
        serde_json::json!({"options":*self.options.borrow(),"snapshot":state.snapshot,"addresses":state.addresses,"publicGrant":state.grant})
    }
    pub fn configure(&self, options: Options) -> Result<(), String> {
        if options.port < 1024
            || (options.selected != "auto" && options.selected.parse::<Ipv4Addr>().is_err())
        {
            return Err("Invalid network settings".into());
        }
        self.options.send_replace(options);
        Ok(())
    }
    pub fn approve(&self, key: Option<String>) -> Result<(), String> {
        let mut state = self.state.write().unwrap_or_else(|e| e.into_inner());
        if let Some(key) = &key
            && !state.addresses.iter().any(|a| {
                a.profile == tapmypc_core::networking::Profile::Public
                    && a.network_key.as_ref() == Some(key)
            })
        {
            return Err("Network changed. Refresh before approving.".into());
        }
        state.grant = key;
        drop(state);
        self.options.send_modify(|_| {});
        Ok(())
    }
}

#[derive(Clone)]
pub enum Route {
    Loopback,
    Bluetooth,
    Lan { address: Ipv4Addr, adapter: String },
    Tailscale { address: Ipv4Addr, adapter: String },
}
#[derive(Clone)]
pub struct Endpoint {
    pub network: NetworkHandle,
    pub route: Route,
}
impl Default for Endpoint {
    fn default() -> Self {
        Self {
            network: Default::default(),
            route: Route::Loopback,
        }
    }
}
impl Endpoint {
    pub async fn allowed(&self) -> bool {
        let (address, adapter, tail) = match &self.route {
            Route::Loopback => return true,
            Route::Bluetooth => {
                let options = self.network.options.borrow();
                return options.enabled && options.bluetooth;
            }
            Route::Lan { address, adapter } => (*address, adapter.clone(), false),
            Route::Tailscale { address, adapter } => (*address, adapter.clone(), true),
        };
        let options = self.network.options.borrow().clone();
        if !options.enabled || tail && !options.tailscale {
            return false;
        }
        let grant = self
            .network
            .state
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .grant
            .clone();
        #[cfg(windows)]
        {
            tokio::task::spawn_blocking(move || {
                crate::platform::windows_network::read().is_ok_and(|addresses| {
                    addresses.iter().any(|a| {
                        a.address == address
                            && a.adapter_id == adapter
                            && if tail {
                                a.is_tailscale
                            } else {
                                !a.is_tailscale && a.eligible(grant.as_deref())
                            }
                    })
                })
            })
            .await
            .unwrap_or(false)
        }
        #[cfg(not(windows))]
        {
            let _ = (address, adapter, tail, grant);
            false
        }
    }
}

pub struct NetworkManager {
    pub handle: NetworkHandle,
    task: JoinHandle<()>,
    stop: tokio::sync::oneshot::Sender<()>,
}
impl NetworkManager {
    pub fn start(
        options: Options,
        services: crate::api::Services,
        identity_pin: String,
        tls: Arc<tokio_rustls::rustls::ServerConfig>,
        discovery: Option<crate::discovery::Identity>,
    ) -> Self {
        let (sender, mut receiver) = watch::channel(options);
        let handle = NetworkHandle {
            state: Default::default(),
            options: sender,
        };
        let active = handle.clone();
        let (stop, mut stopping) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(async move {
            let mut identity_updates = services
                .live_identity
                .as_ref()
                .map(|identity| identity.subscribe());
            let mut servers: Vec<(SocketAddr, String, ServerTask)> = vec![];
            let mut advertisement: Option<crate::discovery::Advertisement> = None;
            #[cfg(windows)]
            let mut bluetooth: Option<(
                crate::platform::windows_bluetooth::BluetoothServer,
                ServerTask,
                uuid::Uuid,
            )> = None;
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(10));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                let identity_changed = async {
                    if let Some(receiver) = &mut identity_updates {
                        let _ = receiver.changed().await;
                    } else {
                        std::future::pending::<()>().await;
                    }
                };
                tokio::select! { _=interval.tick()=>{}, _=receiver.changed()=>{}, _=identity_changed=>{}, _=&mut stopping=>break }
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                let discovery = discovery.as_ref().map(|initial| {
                    let mut current = initial.clone();
                    if let Some(identity) = &services.live_identity {
                        let snapshot = identity.snapshot();
                        current.key_pin = snapshot.key_pin;
                        current.certificate_fingerprint = snapshot.fingerprint;
                    }
                    current
                });
                let options = receiver.borrow_and_update().clone();
                let identity_ready = services
                    .live_identity
                    .as_ref()
                    .is_none_or(|identity| identity.snapshot().ready);
                let restart = {
                    let mut state = active.state.write().unwrap_or_else(|e| e.into_inner());
                    std::mem::take(&mut state.restart)
                };
                if restart {
                    for (_, _, server) in servers.drain(..) {
                        server.stop().await;
                    }
                    services.credential.clear_presence(None).await;
                    if let Some(old) = advertisement.take() {
                        old.stop().await;
                    }
                    #[cfg(windows)]
                    {
                        stop_bluetooth(bluetooth.take()).await;
                    }
                }
                #[cfg(windows)]
                let addresses = tokio::task::spawn_blocking(crate::platform::windows_network::read)
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .unwrap_or_default();
                #[cfg(not(windows))]
                let addresses = vec![];

                #[cfg(windows)]
                {
                    let service = options.bluetooth_service;
                    let configured =
                        options.bluetooth && options.enabled && identity_ready && service.is_some();
                    let mut failure = None;
                    let allowed = configured
                        && match crate::platform::windows_bluetooth::radio_ready().await {
                            Ok(ready) => ready,
                            Err(reason) => {
                                services.diagnostics.transport(reason, true);
                                failure = Some(reason.to_owned());
                                // Unknown is not evidence of Off. Retain an existing listener;
                                // an explicit disable or known-Off reading still stops it.
                                bluetooth.is_some()
                            }
                        };
                    if !allowed
                        || bluetooth
                            .as_ref()
                            .is_some_and(|(transport, server, active)| {
                                Some(*active) != service
                                    || transport.is_finished()
                                    || server.is_finished()
                            })
                    {
                        if bluetooth.is_some() {
                            services
                                .credential
                                .clear_presence(Some(tapmypc_core::presence::Transport::Bluetooth))
                                .await;
                        }
                        stop_bluetooth(bluetooth.take()).await;
                    }
                    if allowed
                        && bluetooth.is_none()
                        && let Some(uuid) = service
                    {
                        if services.host.fixture
                            && uuid.to_string() == tapmypc_core::bluetooth::SERVICE
                            && crate::platform::windows_identity::legacy_running()
                        {
                            failure = Some("The C# host owns the Bluetooth service.".to_owned());
                        } else {
                            let result = async {
                                let listener =
                                    tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
                                        .await
                                        .map_err(|_| "Bluetooth loopback bind failed".to_owned())?;
                                let address = listener.local_addr().map_err(|_| {
                                    "Bluetooth loopback address unavailable".to_owned()
                                })?;
                                let endpoint = Endpoint {
                                    network: active.clone(),
                                    route: Route::Bluetooth,
                                };
                                let app = crate::api::router(
                                    services.clone(),
                                    address.to_string(),
                                    &identity_pin,
                                    endpoint,
                                );
                                let server = ServerTask(tokio::spawn(crate::server::serve(
                                    listener,
                                    app,
                                    tls.clone(),
                                    services.power.clone(),
                                    Some(services.diagnostics.clone()),
                                )));
                                let transport = tokio::time::timeout(
                                    std::time::Duration::from_secs(10),
                                    crate::platform::windows_bluetooth::BluetoothServer::start(
                                        address,
                                        windows::core::GUID::from_u128(uuid.as_u128()),
                                        services.diagnostics.clone(),
                                    ),
                                )
                                .await
                                .map_err(|_| "Bluetooth startup timed out".to_owned())??;
                                Ok::<_, String>((transport, server, uuid))
                            }
                            .await;
                            match result {
                                Ok(started) => bluetooth = Some(started),
                                Err(error) => failure = Some(error),
                            }
                        }
                    }
                    let info = bluetooth
                        .as_ref()
                        .map(|(transport, _, _)| transport.info.clone())
                        .unwrap_or_else(|| tapmypc_core::bluetooth::ConnectionInfo {
                            message: Some(failure.unwrap_or_else(|| {
                                if allowed {
                                    "Bluetooth service is unavailable.".into()
                                } else {
                                    "Bluetooth is stopped or the radio is unavailable/off.".into()
                                }
                            })),
                            ..Default::default()
                        });
                    let mut state = active.state.write().unwrap_or_else(|e| e.into_inner());
                    if state.bluetooth.available != info.available
                        || state.bluetooth.message != info.message
                    {
                        services.diagnostics.transport(
                            if info.available {
                                "Listener ready"
                            } else {
                                "Listener unavailable"
                            },
                            !info.available,
                        );
                    }
                    state.bluetooth = info;
                }
                let grant = active
                    .state
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .grant
                    .clone();
                let mut desired = vec![];
                if options.enabled && identity_ready {
                    if let Ok(ip) = tapmypc_core::networking::select(
                        &options.selected,
                        &addresses,
                        grant.as_deref(),
                    ) {
                        if let Some(adapter) = addresses.iter().find(|a| a.address == ip) {
                            desired.push((
                                SocketAddr::from((ip, options.port)),
                                adapter.adapter_id.clone(),
                                false,
                            ));
                        } else if ip.is_loopback() {
                            desired.push((
                                SocketAddr::from((ip, options.port)),
                                String::new(),
                                false,
                            ));
                        }
                    }
                    if options.tailscale
                        && let Some(adapter) = addresses.iter().find(|a| a.is_tailscale)
                    {
                        desired.push((
                            SocketAddr::from((adapter.address, options.port)),
                            adapter.adapter_id.clone(),
                            true,
                        ));
                    }
                }
                let mut keep = vec![];
                for (address, adapter, task) in servers.drain(..) {
                    if desired
                        .iter()
                        .any(|(a, id, _)| *a == address && *id == adapter)
                        && !task.is_finished()
                    {
                        keep.push((address, adapter, task));
                    } else {
                        task.stop().await;
                        services.credential.clear_presence(None).await;
                    }
                }
                servers = keep;
                for (address, adapter, tail) in &desired {
                    if servers
                        .iter()
                        .any(|(a, id, _)| a == address && id == adapter)
                    {
                        continue;
                    }
                    let Ok(listener) = tokio::net::TcpListener::bind(address).await else {
                        continue;
                    };
                    let route = if address.ip().is_loopback() {
                        Route::Loopback
                    } else if *tail {
                        Route::Tailscale {
                            address: match address.ip() {
                                std::net::IpAddr::V4(ip) => ip,
                                _ => continue,
                            },
                            adapter: adapter.clone(),
                        }
                    } else {
                        Route::Lan {
                            address: match address.ip() {
                                std::net::IpAddr::V4(ip) => ip,
                                _ => continue,
                            },
                            adapter: adapter.clone(),
                        }
                    };
                    let endpoint = Endpoint {
                        network: active.clone(),
                        route,
                    };
                    let app = crate::api::router(
                        services.clone(),
                        address.to_string(),
                        &identity_pin,
                        endpoint,
                    );
                    let task = tokio::spawn(crate::server::serve(
                        listener,
                        app,
                        tls.clone(),
                        services.power.clone(),
                        None,
                    ));
                    servers.push((*address, adapter.clone(), ServerTask(task)));
                }
                let lan = servers.iter().find(|(address, _, _)| {
                    desired.iter().any(|(d, _, tail)| d == address && !*tail)
                });
                let tail = servers.iter().find(|(address, _, _)| {
                    desired.iter().any(|(d, _, tail)| d == address && *tail)
                });
                let selected = lan.and_then(|(address, _, _)| {
                    addresses
                        .iter()
                        .find(|a| a.address.to_string() == address.ip().to_string())
                });
                let advertised = lan.and_then(|(address, _, _)| match address {
                    SocketAddr::V4(address)
                        if !address.ip().is_loopback()
                            && selected.is_some_and(|a| {
                                !a.is_tailscale && a.eligible(grant.as_deref())
                            }) =>
                    {
                        Some(*address)
                    }
                    _ => None,
                });
                if advertisement.as_ref().is_some_and(|a| {
                    Some(a.endpoint) != advertised || discovery.as_ref() != Some(&a.identity)
                }) && let Some(old) = advertisement.take()
                {
                    old.stop().await;
                }
                if advertisement.is_none()
                    && let (Some(identity), Some(address)) = (&discovery, advertised)
                {
                    advertisement = crate::discovery::Advertisement::start(identity, address).ok();
                }
                let snapshot = Snapshot {
                    local_address: lan.map(|(a, _, _)| format!("https://{a}")),
                    tailscale_address: tail.map(|(a, _, _)| format!("https://{a}")),
                    wake_on_lan: selected.and_then(|a| a.wake_on_lan.clone()),
                    local_adapter_kind: selected.and_then(|a| a.adapter_kind.clone()),
                    local_candidates: tapmypc_core::networking::recovery_candidates(
                        &options.selected,
                        &addresses,
                        grant.as_deref(),
                    ),
                };
                let mut state = active.state.write().unwrap_or_else(|e| e.into_inner());
                state.addresses = addresses;
                state.snapshot = snapshot;
            }
            #[cfg(windows)]
            stop_bluetooth(bluetooth.take()).await;
            for (_, _, server) in servers {
                server.stop().await;
            }
            services.credential.clear_presence(None).await;
            if let Some(advertisement) = advertisement {
                advertisement.stop().await;
            }
        });
        Self { handle, task, stop }
    }
    pub async fn shutdown(self) {
        let _ = self.stop.send(());
        let _ = self.task.await;
    }
}

struct ServerTask(JoinHandle<()>);
impl ServerTask {
    fn is_finished(&self) -> bool {
        self.0.is_finished()
    }
    async fn stop(mut self) {
        self.0.abort();
        let _ = (&mut self.0).await;
    }
}
impl Drop for ServerTask {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[cfg(windows)]
async fn stop_bluetooth(
    active: Option<(
        crate::platform::windows_bluetooth::BluetoothServer,
        ServerTask,
        uuid::Uuid,
    )>,
) {
    if let Some((transport, server, _)) = active {
        transport.stop().await;
        server.stop().await;
    }
}

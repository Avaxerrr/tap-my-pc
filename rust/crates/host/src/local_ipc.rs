use crate::pairing::{Credentials, LocalCommand};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::windows::named_pipe::NamedPipeServer,
    time::{Duration, timeout},
};

#[derive(Clone)]
pub struct LocalServices {
    pub diagnostics: crate::diagnostics::Diagnostics,
    pub firewall: crate::firewall_management::Controller,
    pub viewer_setup: crate::remote_desktop::Controller,
    pub viewer_backend: crate::viewer_backend::Backend,
    pub dashboard_events: tokio::sync::mpsc::Sender<crate::platform::windows_tray::Event>,
    pub identity_controller: Option<crate::identity_lifecycle::Controller>,
    pub live_identity: crate::live_identity::Live,
    pub host: crate::host_info::Info,
    pub network: crate::network::NetworkHandle,
    pub credentials: Credentials,
    pub audio: Option<crate::audio::AudioHandle>,
    pub controls: crate::controls::Controls,
    pub power: crate::power::PowerHandle,
    pub address: String,
}
impl LocalServices {
    async fn execute(&self, request: serde_json::Value) -> Result<serde_json::Value, String> {
        if request["command"] == "openPairing" && !self.live_identity.snapshot().ready {
            return Err("Recover the PC connection identity before opening pairing".into());
        }
        match request.get("command").and_then(|c| c.as_str()) {
            Some("exportCertificate") => {
                let thumbprint = self.live_identity.snapshot().certificate_thumbprint;
                let pem = tokio::task::spawn_blocking(move || {
                    crate::platform::windows_tls::export_public(&thumbprint)
                })
                .await
                .map_err(|_| "Certificate export worker failed")??;
                Ok(serde_json::json!({"publicCertificate":pem}))
            }
            Some("generateViewerPassword") => Ok(
                serde_json::json!({"viewerPassword":crate::platform::windows_tls::viewer_password()?}),
            ),
            Some("openDashboard") => {
                self.dashboard_events
                    .try_send(crate::platform::windows_tray::Event::Open)
                    .map_err(|_| "Settings request queue unavailable")?;
                Ok(serde_json::json!({"requested":true}))
            }
            Some("setStartup") => {
                if self.host.fixture {
                    return Err("Startup changes unavailable in isolated fixtures".into());
                }
                let enabled = request["enabled"]
                    .as_bool()
                    .ok_or("Startup preference must be true or false")?;
                let status = tokio::task::spawn_blocking(move || {
                    crate::platform::windows_startup::set_enabled(enabled)
                })
                .await
                .map_err(|_| "Startup worker failed")??;
                Ok(serde_json::json!({"startup":status}))
            }
            Some("renewIdentity") => {
                self.identity_controller
                    .as_ref()
                    .ok_or("Persisted identity maintenance unavailable")?
                    .renew(true)
                    .await
            }
            Some("resetIdentity") => {
                if request["confirmed"] != true {
                    return Err("Confirm identity reset locally first".into());
                }
                let expected = request["expectedKeyPin"]
                    .as_str()
                    .ok_or("Current PC identity required for confirmation")?;
                let network = self.network.snapshot();
                let address = network
                    .local_address
                    .or(network.tailscale_address)
                    .and_then(|url| {
                        url.strip_prefix("https://")
                            .and_then(|s| s.parse::<std::net::SocketAddrV4>().ok())
                    })
                    .map(|a| *a.ip())
                    .unwrap_or(std::net::Ipv4Addr::LOCALHOST);
                self.identity_controller
                    .as_ref()
                    .ok_or("Persisted identity maintenance unavailable")?
                    .reset(expected.into(), address)
                    .await
            }
            Some("diagnostics") => {
                match request["operation"].as_str() {
                    Some("report") => {
                        return Ok(
                            serde_json::json!({"diagnosticsReport":self.diagnostics.report()}),
                        );
                    }
                    Some("clear") => self.diagnostics.clear(),
                    Some("toggleVerbose") => self.diagnostics.toggle_verbose(),
                    _ => return Err("Invalid diagnostics operation".into()),
                }
                Ok(serde_json::json!({"diagnostics":self.diagnostics.snapshot()}))
            }
            Some("firewall") => {
                let operation = match request["operation"].as_str() {
                    Some("Check") => crate::firewall_management::Operation::Check,
                    Some("Allow") => crate::firewall_management::Operation::Allow,
                    Some("Cleanup") => crate::firewall_management::Operation::Cleanup,
                    _ => return Err("Invalid firewall operation".into()),
                };
                self.firewall.begin(operation)?;
                Ok(serde_json::json!({"requested":true}))
            }
            Some("beginRemoteDesktop") => {
                let operation = serde_json::from_value(request["request"].clone())
                    .map_err(|_| "Invalid capture service request")?;
                Ok(serde_json::json!({"operationId":self.viewer_setup.begin(operation)?}))
            }
            Some("dismissViewerPassword") => {
                let id = request["id"]
                    .as_str()
                    .and_then(|s| uuid::Uuid::parse_str(s).ok())
                    .ok_or("Invalid setup result")?;
                self.viewer_setup.dismiss_password(id)?;
                Ok(serde_json::json!({"dismissed":true}))
            }
            Some("remoteDesktopStatus") => {
                let status = self.viewer_backend.inventory(true).await?;
                Ok(serde_json::json!({"remoteDesktop":status}))
            }
            Some("monitoringStatus") => {
                let snapshot = crate::monitoring::read().await;
                let (status, details) = match snapshot {
                    Some(snapshot) => (
                        if snapshot.stale(time::OffsetDateTime::now_utc()) {
                            "Stats out of date"
                        } else {
                            "Receiving stats"
                        },
                        format!("Last updated at {}", snapshot.generated_at_utc),
                    ),
                    None => (
                        "Stats unavailable",
                        "Open PC Stats Tray and select Show Stats → Local apps.".into(),
                    ),
                };
                Ok(serde_json::json!({"monitoring":{"status":status,"details":details}}))
            }
            Some("bluetoothStatus") => Ok(serde_json::to_value(
                crate::platform::windows_bluetooth::radio_status().await,
            )
            .map_err(|_| "Bluetooth status failed")?),
            Some("configureNetwork") => {
                let options: crate::network::Options =
                    serde_json::from_value(request["options"].clone())
                        .map_err(|_| "Invalid network options")?;
                if options.port < 1024
                    || (options.selected != "auto"
                        && options.selected.parse::<std::net::Ipv4Addr>().is_err())
                {
                    return Err("Invalid network options".into());
                }
                if matches!(self.credentials, Credentials::Paired(_)) {
                    let saved = self
                        .credentials
                        .local(LocalCommand::State)
                        .await
                        .map_err(|_| "Could not read settings")?;
                    let mut value: tapmypc_core::preferences::HostPreferences =
                        serde_json::from_value(saved["preferences"].clone())
                            .map_err(|_| "Saved settings invalid")?;
                    value.address = options.selected.clone();
                    value.port = options.port;
                    value.connections_enabled = options.enabled;
                    value.tailscale_enabled = options.tailscale;
                    value.bluetooth_enabled = options.bluetooth;
                    self.credentials
                        .local(LocalCommand::Preferences { value })
                        .await
                        .map_err(|_| "Settings could not be saved; active connections unchanged")?;
                }
                self.network.configure(options)?;
                self.credentials.clear_presence(None).await;
                Ok(serde_json::json!({"configured":true}))
            }
            Some("approveNetwork") => {
                let key = if request["key"].is_null() {
                    None
                } else {
                    Some(
                        request["key"]
                            .as_str()
                            .ok_or("Invalid network key")?
                            .to_owned(),
                    )
                };
                self.network.approve(key)?;
                Ok(serde_json::json!({"approved":true}))
            }
            Some("networks") => {
                let addresses = tokio::task::spawn_blocking(crate::platform::windows_network::read)
                    .await
                    .map_err(|_| "Network reader failed")??;
                Ok(serde_json::json!({"networks":addresses}))
            }
            Some("setVolume") => {
                let volume = request
                    .get("volume")
                    .and_then(|v| v.as_i64())
                    .and_then(|v| i32::try_from(v).ok())
                    .ok_or("Invalid volume")?;
                let feedback = self
                    .audio
                    .as_ref()
                    .ok_or("Audio unavailable")?
                    .set_volume(volume)
                    .await
                    .map_err(|e| format!("{e:?}"))?;
                Ok(serde_json::json!({"feedback":feedback}))
            }
            Some("setMute") => {
                let muted = request
                    .get("muted")
                    .and_then(|v| v.as_bool())
                    .ok_or("Invalid mute state")?;
                let feedback = self
                    .audio
                    .as_ref()
                    .ok_or("Audio unavailable")?
                    .set_mute(muted)
                    .await
                    .map_err(|e| format!("{e:?}"))?;
                Ok(serde_json::json!({"feedback":feedback}))
            }
            Some("cancelTimer") => {
                let id = request
                    .get("id")
                    .and_then(|v| v.as_str())
                    .and_then(|v| uuid::Uuid::parse_str(v).ok())
                    .ok_or("Invalid timer")?;
                Ok(serde_json::json!({"canceled":self.power.cancel(id)}))
            }
            _ => {
                let command: LocalCommand =
                    serde_json::from_value(request).map_err(|_| "Invalid local request")?;
                if let LocalCommand::AddShortcut {
                    kind: tapmypc_core::preferences::ShortcutKind::App,
                    target,
                    ..
                } = &command
                {
                    crate::platform::windows_shortcuts::validate_app(target)?;
                }
                let read_state = matches!(command, LocalCommand::State);
                let mut result = self
                    .credentials
                    .local(command)
                    .await
                    .map_err(|e| format!("{e:?}"))?;
                if read_state {
                    result["viewerSetup"] = self.viewer_setup.snapshot();
                    result["firewall"] = self.firewall.snapshot();
                    result["diagnostics"] = self.diagnostics.snapshot();
                    result["startup"] = match tokio::task::spawn_blocking(
                        crate::platform::windows_startup::status,
                    )
                    .await
                    {
                        Ok(Ok(status)) => serde_json::to_value(status)
                            .map_err(|_| "Startup status unavailable")?,
                        _ => serde_json::json!({"available":false,"enabled":false,"conflict":true}),
                    };
                    result["identityMaintenanceAvailable"] =
                        self.identity_controller.is_some().into();
                    result["identity"] = serde_json::to_value(self.live_identity.snapshot())
                        .map_err(|_| "Identity metadata unavailable")?;
                    result["host"] = serde_json::json!({"name":self.host.name,"version":self.host.version,"fixture":self.host.fixture});
                    let snapshot = self.network.snapshot();
                    let pairing_address = snapshot
                        .local_address
                        .clone()
                        .unwrap_or_else(|| self.address.clone());
                    result["address"] = pairing_address.clone().into();
                    result["network"] = self.network.local_state();
                    result["bluetoothConnection"] = serde_json::to_value(self.network.bluetooth())
                        .map_err(|_| "Bluetooth metadata unavailable")?;
                    if let Ok(status) = self.viewer_backend.inventory(false).await {
                        result["remoteDesktop"] = serde_json::to_value(status)
                            .map_err(|_| "Capture service metadata unavailable")?;
                    }
                    result["audio"] = serde_json::to_value(match &self.audio {
                        Some(audio) => audio.read().await.ok().and_then(|s| s.0),
                        None => None,
                    })
                    .map_err(|_| "Audio serialization failed")?;
                    result["scheduler"] = serde_json::to_value(self.power.state())
                        .map_err(|_| "Timer serialization failed")?;
                    result["activity"] = serde_json::to_value(self.controls.activity.recent())
                        .map_err(|_| "Activity serialization failed")?;
                    let invite = &result["invitation"];
                    if invite.is_object() {
                        result["pairingQr"] = serde_json::json!({"type":"tapmypc-pair","version":1,"name":self.host.name,"address":pairing_address,"fingerprint":self.live_identity.snapshot().fingerprint,"secret":invite["secret"],"expiresAt":invite["expiresAt"]}).to_string().into();
                    }
                }
                Ok(result)
            }
        }
    }
}

/// Same-user and SYSTEM only, remote clients rejected. Never hosted on HTTPS.
pub async fn serve(
    name: String,
    mut server: NamedPipeServer,
    services: LocalServices,
) -> std::io::Result<()> {
    loop {
        server.connect().await?;
        // Retain an instance continuously so another user cannot claim the name.
        let next = crate::platform::local_security::pipe(&name, false)?;
        let _ = timeout(Duration::from_secs(3), async {
            let mut line = Vec::new();
            BufReader::new((&mut server).take(4097)).read_until(b'\n', &mut line).await?;
            let result = if line.len() <= 4096 && line.last() == Some(&b'\n') {
                match serde_json::from_slice::<serde_json::Value>(&line) {
                    Ok(command) => {
                        let name=command.get("command").and_then(|v|v.as_str()).filter(|s|s.len()<=64).map(str::to_owned);
                        match services.execute(command).await {
                            Ok(value)=>serde_json::json!({"ok":true,"result":value,"command":name}),
                            Err(error)=>serde_json::json!({"ok":false,"error":error,"command":name}),
                        }
                    },
                    Err(_) => serde_json::json!({"ok":false,"error":"Invalid local request"}),
                }
            } else { serde_json::json!({"ok":false,"error":"Local request exceeds bound or lacks newline"}) };
            let mut bytes = serde_json::to_vec(&result)?; bytes.push(b'\n'); server.write_all(&bytes).await?;
            std::io::Result::Ok(())
        }).await;
        server = next;
    }
}

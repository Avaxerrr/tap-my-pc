#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod api;
mod audio;
#[cfg(test)]
mod behavior_tests;
#[cfg(windows)]
mod bootstrap;
mod capture;
mod clock;
mod config;
mod controls;
mod diagnostics;
mod discovery;
#[cfg(windows)]
mod feedback;
mod firewall;
#[cfg(windows)]
mod firewall_management;
mod host_info;
#[cfg(windows)]
mod identity_lifecycle;
mod idle_io;
mod legacy;
mod live_identity;
#[cfg(windows)]
mod local_ipc;
mod migration;
mod monitoring;
mod monitors;
mod network;
mod pairing;
#[cfg(windows)]
mod platform;
mod power;
#[cfg(windows)]
mod radios;
#[cfg(windows)]
mod remote_desktop;
mod request_policy;
mod rollback;
#[cfg(windows)]
mod runtime_endpoint;
mod server;
mod shortcuts;
mod storage;
mod streaming;
mod viewer_backend;
mod wake;

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let _winrt = platform::winrt_async::Apartment::initialize(false)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(4)
        .build()?;
    let result = runtime.block_on(run());
    runtime.shutdown_timeout(std::time::Duration::from_secs(3));
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    if let Err(error) = &result
        && (arguments.is_empty() || (arguments.len() == 1 && arguments[0] == "--tray"))
        && let Ok(executable) = std::env::current_exe()
    {
        let _ = std::process::Command::new(executable.with_file_name("tapmypc-desktop.exe"))
            .arg("--startup-error")
            .arg(error.to_string())
            .spawn();
    }
    result
}
#[cfg(windows)]
async fn run() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    use hyper_util::service::TowerToHyperService;
    use std::{sync::Arc, time::Duration};
    use tokio::{
        net::TcpListener,
        sync::Semaphore,
        task::JoinSet,
        time::{sleep, timeout},
    };
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() == 4 && (args[0] == "--apply-rollback" || args[0] == "--apply-rollback-isolated")
    {
        rollback::apply(
            std::path::Path::new(&args[1]),
            std::path::Path::new(&args[2]),
            std::path::Path::new(&args[3]),
            args[0] == "--apply-rollback-isolated",
        )?;
        return Ok(());
    }
    if args.len() == 2 && args[0] == "--open-candidate" {
        if runtime_endpoint::open_existing(std::path::Path::new(&args[1])).await {
            return Ok(());
        }
        return Err("No matching owner host is available".into());
    }
    if args.len() == 3 && args[0] == "--prepare-rollback" {
        rollback::prepare(
            std::path::Path::new(&args[1]),
            std::path::Path::new(&args[2]),
        )?;
        return Ok(());
    }
    if args.len() == 2 && args[0] == "--service-status-isolated" {
        let output = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&args[1])?;
        let status = platform::windows_remote_desktop::read()?;
        serde_json::to_writer_pretty(output, &status)?;
        return Ok(());
    }
    if args.len() == 3
        && (args[0] == "--provision-isolated" || args[0] == "--provision-abort-isolated")
    {
        let config = config::FixtureConfig::load(&args[1])?;
        let name = config
            .new_identity_name
            .as_deref()
            .ok_or("Explicit isolated identity name required")?;
        let output = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&args[2])?;
        let pending =
            platform::windows_identity_new::create(std::net::Ipv4Addr::LOCALHOST, Some(name))?;
        let (_tls, pin, _) = platform::windows_tls::load(&pending.binding.certificate_ref)?;
        if pin != pending.binding.key_pin {
            return Err("New identity failed signing/pin preflight".into());
        }
        serde_json::to_writer(
            &output,
            &serde_json::json!({"certificateThumbprint":pending.binding.certificate_ref,"keyName":pending.key_name,"keyPin":pending.binding.key_pin}),
        )?;
        output.sync_all()?;
        if args[0] == "--provision-isolated" {
            pending.commit();
        }
        return Ok(());
    }
    if matches!(args.len(), 3 | 4) && args[0] == "--prepare-migration" {
        let current = std::path::PathBuf::from(&args[1]);
        let legacy = (args.len() == 4).then(|| std::path::PathBuf::from(&args[2]));
        migration::prepare(
            &current,
            legacy.as_deref(),
            &std::path::PathBuf::from(&args[args.len() - 1]),
        )?;
        return Ok(());
    }
    if matches!(args.len(), 3 | 4) && args[0] == "--inspect-legacy" {
        use sha2::{Digest, Sha256};
        let current = std::path::PathBuf::from(&args[1]);
        let legacy = (args.len() == 4).then(|| std::path::PathBuf::from(&args[2]));
        let snapshot = legacy::Snapshot::read(&current, legacy.as_deref())?;
        let pin = platform::windows_certificate::public_key_pin(&snapshot.certificate_thumbprint)?;
        if let Some(other) = &snapshot.fallback_identity
            && platform::windows_certificate::public_key_pin(other)? != pin
        {
            return Err(
                "C# fallback credentials belong to a different PC key; automatic merge refused"
                    .into(),
            );
        }
        snapshot.recheck()?;
        let digests: Vec<_> = snapshot.files.iter().map(|file| serde_json::json!({"name":file.name,"legacy":file.legacy,"sha256":Sha256::digest(&file.bytes).iter().map(|b|format!("{b:02X}")).collect::<String>()})).collect();
        let output = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&args[args.len() - 1])?;
        serde_json::to_writer_pretty(
            output,
            &serde_json::json!({"readOnly":true,"identityKeyPin":pin,"clients":snapshot.pairing.devices.len(),"shortcuts":snapshot.pairing.shortcuts.len(),"preferences":snapshot.pairing.host,"appearance":snapshot.pairing.appearance,"protection":snapshot.pairing.protection,"sourceDigests":digests}),
        )?;
        return Ok(());
    }
    if args.len() == 3 && args[0] == "--capture-native-isolated" {
        let config = config::FixtureConfig::load(&args[1])?;
        if !config.viewer_audio {
            return Err("Explicit native viewer-audio opt-in required".into());
        }
        let output = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&args[2])?;
        let source = capture::Source::new(capture::Mode::Native);
        let (mut silence, ready) = platform::windows_capture::Worker::silence_fixture()?;
        tokio::time::timeout(Duration::from_secs(3), ready).await???;
        let captured = source.start().await?;
        let mut decoder = opus::Decoder::new(48000, opus::Channels::Stereo)?;
        let until = tokio::time::Instant::now() + Duration::from_secs(1);
        let mut packets = 0;
        while let Ok(result) = tokio::time::timeout_at(until, captured.next()).await {
            let Some(packet) = result? else {
                break;
            };
            if decoder.decode(&packet, &mut [0; 1920], false)? != 960 {
                return Err("Unexpected playback frame length".into());
            }
            packets += 1;
        }
        captured.shutdown().await?;
        silence.shutdown().await?;
        if packets == 0 {
            return Err(
                "Native loopback produced no packets during silent playback fixture".into(),
            );
        }
        serde_json::to_writer(
            output,
            &serde_json::json!({"nativeReady":true,"packetCount":packets,"stopped":true,"rawAudioSaved":false}),
        )?;
        return Ok(());
    }
    if args.len() == 3 && (args[0] == "--renew-isolated" || args[0] == "--renew-abort-isolated") {
        let config = config::FixtureConfig::load(&args[1])?;
        let output = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&args[2])?;
        let pending =
            platform::windows_certificate::prepare_renewal(&config.certificate_thumbprint)?;
        let needed = platform::windows_certificate::renewal_needed(&config.certificate_thumbprint)?;
        serde_json::to_writer(
            &output,
            &serde_json::json!({"certificateThumbprint":pending.thumbprint,"renewalNeeded":needed}),
        )?;
        output.sync_all()?;
        if args[0] == "--renew-isolated" {
            pending.commit();
        }
        return Ok(());
    }
    let normal_mode = args.is_empty() || (args.len() == 1 && args[0] == "--tray");
    let open_dashboard = !(args.len() == 1 && args[0] == "--tray");
    let candidate_mode = normal_mode || (args.len() == 2 && args[0] == "--candidate");
    if normal_mode
        && platform::windows_identity::legacy_running()
        && (!open_dashboard
            || runtime_endpoint::open_existing(&bootstrap::default_directory()?).await)
    {
        return Ok(());
    }
    let (mut config, mut candidate_store, _instance, mut renewal, mut startup_warning) =
        if candidate_mode {
            let candidate = if normal_mode {
                bootstrap::normal()?
            } else {
                bootstrap::candidate(std::path::Path::new(&args[1]))?
            };
            (
                candidate.config,
                Some(candidate.store),
                Some(candidate.instance),
                candidate.renewal,
                candidate.warning,
            )
        } else if args.len() == 3 && args[0] == "--fixture" {
            (
                config::FixtureConfig::load(&args[1])?,
                None,
                None,
                None,
                None,
            )
        } else {
            return Err(
                "Use --candidate prepared-directory or --fixture config.json readiness.json".into(),
            );
        };
    let wrong_key = if let Some(store) = &candidate_store {
        use tapmypc_core::identity::IdentityStore;
        let expected = store
            .identity()
            .map_err(|_| "Candidate identity unavailable")?
            .key_pin;
        platform::windows_certificate::public_key_pin(&config.certificate_thumbprint)
            .is_ok_and(|pin| !pin.eq_ignore_ascii_case(&expected))
    } else {
        false
    };
    let loaded = if wrong_key {
        Err("Candidate certificate pin mismatch".into())
    } else {
        platform::windows_tls::load(&config.certificate_thumbprint)
    };
    let (tls, live_identity) = match loaded {
        Ok((tls, pin, fingerprint)) => {
            if let Some(store) = &candidate_store {
                use tapmypc_core::identity::IdentityStore;
                if !store
                    .identity()
                    .map_err(|_| "Candidate identity unavailable")?
                    .key_pin
                    .eq_ignore_ascii_case(&pin)
                {
                    return Err("Candidate certificate pin mismatch".into());
                }
            }
            live_identity::Live::attach(
                tls,
                live_identity::Snapshot {
                    ready: true,
                    key_pin: pin,
                    certificate_thumbprint: config.certificate_thumbprint.clone(),
                    fingerprint,
                },
            )
        }
        Err(error) if candidate_mode || config.identity_fixture => {
            let pin = if let Some(store) = &candidate_store {
                use tapmypc_core::identity::IdentityStore;
                store
                    .identity()
                    .map_err(|_| "Candidate identity unavailable")?
                    .key_pin
            } else {
                platform::windows_certificate::public_key_pin(&config.certificate_thumbprint)?
            };
            startup_warning = Some(format!(
                "Connection identity cannot serve HTTPS: {error}. Check the PC clock and renew or reset locally. Existing phone access has not been replaced."
            ));
            live_identity::Live::unavailable(live_identity::Snapshot {
                ready: false,
                key_pin: pin,
                certificate_thumbprint: config.certificate_thumbprint.clone(),
                fingerprint: String::new(),
            })?
        }
        Err(error) => return Err(error),
    };
    let identity_pin = live_identity.snapshot().key_pin;
    let leaf_fingerprint = live_identity.snapshot().fingerprint;
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
    let address = listener.local_addr()?;
    let activity = tapmypc_core::activity::ActivityFeed::default();
    let (activity_events, mut activity_receive) = tokio::sync::mpsc::channel(32);
    activity.observe(move |event| {
        let _ = activity_events.try_send(event.clone());
    });
    if let Some(warning) = startup_warning {
        activity.publish(controls::notice("Connection identity", warning, "Failed"));
    }
    if normal_mode
        && let Ok(Err(error)) =
            tokio::task::spawn_blocking(platform::windows_startup::reconcile_enabled).await
    {
        activity.publish(controls::notice("Windows startup", error, "Failed"));
    }
    let controls = controls::Controls::new(
        config.windows_controls || config.simulated_controls,
        config.simulated_controls,
        activity.clone(),
    );
    let power_worker = power::PowerWorker::start(controls.clone());
    let audio_worker = if config.windows_audio {
        Some(audio::AudioWorker::with_activity(
            || {
                Ok((
                    platform::windows_audio::ComApartment::initialize()?,
                    platform::windows_audio::WindowsAudio,
                ))
            },
            activity.clone(),
        )?)
    } else {
        None
    };
    let local_name = format!(r"\\.\pipe\TapMyPC-rust-{}", uuid::Uuid::new_v4());
    let local_server = platform::local_security::pipe(&local_name, true)?;
    let (tray_events, mut tray_receive) = tokio::sync::mpsc::channel(8);
    let tray = if config.tray {
        Some(platform::windows_tray::Tray::start(
            tray_events.clone(),
            !config.fixture_only,
            {
                let power = power_worker.handle.clone();
                Arc::new(move |id| power.cancel(id))
            },
        )?)
    } else {
        None
    };
    let credentials = if let Some(directory) = &config.pairing_directory {
        let store = if let Some(mut store) = candidate_store.take() {
            migration::activate(directory, &store)?;
            if let Some(pending) = renewal.take() {
                use tapmypc_core::{
                    identity::{Binding, IdentityStore},
                    pairing::PairingStore,
                };
                let state = store
                    .load()
                    .map_err(|_| "Cannot load authorization for renewal")?;
                store
                    .publish_identity(
                        &Binding {
                            key_pin: identity_pin.clone(),
                            certificate_ref: pending.thumbprint.clone(),
                        },
                        &state,
                    )
                    .map_err(|_| "Cannot publish renewed identity; previous state retained")?;
                pending.commit();
            }
            Ok(store)
        } else if config.identity_fixture {
            storage::FileStore::identity_fixture(
                directory,
                &tapmypc_core::identity::Binding {
                    key_pin: identity_pin.clone(),
                    certificate_ref: config.certificate_thumbprint.clone(),
                },
                config.initialize_pairing,
            )
        } else if config.initialize_pairing {
            storage::FileStore::initialize(directory, &identity_pin)
        } else {
            storage::FileStore::open(directory, &identity_pin)
        }
        .map_err(|error| format!("Pairing storage: {error:?}"))?;
        let mut pairing = tapmypc_core::pairing::Pairing::load(store)
            .map_err(|error| format!("Pairing state: {error:?}"))?;
        if live_identity.snapshot().ready {
            pairing
                .initial(time::OffsetDateTime::now_utc())
                .map_err(|error| format!("Initial enrollment: {error:?}"))?;
        }
        if config.use_saved_preferences {
            let saved = pairing.preferences();
            config.network.enabled = saved.connections_enabled;
            config.network.selected = saved.address;
            config.network.port = saved.port;
            config.network.tailscale = saved.tailscale_enabled;
            config.network.bluetooth = saved.bluetooth_enabled;
            config.network.bluetooth_service =
                Some(uuid::Uuid::parse_str(tapmypc_core::bluetooth::SERVICE)?);
        }
        pairing::Credentials::Paired(Arc::new(std::sync::Mutex::new(pairing)))
    } else {
        pairing::Credentials::Fixture(Arc::new(
            tapmypc_core::authentication::CredentialHash::from_hex(
                config.token_hash.as_deref().ok_or("Missing fixture hash")?,
            )?,
        ))
    };
    let identity_controller = (candidate_mode || config.identity_fixture).then(|| {
        identity_lifecycle::Controller::new(
            credentials.clone(),
            live_identity.clone(),
            if config.fixture_only {
                config.new_identity_name.clone()
            } else {
                None
            },
        )
    });
    let maintenance = if candidate_mode {
        identity_controller
            .clone()
            .map(|controller| identity_lifecycle::Maintenance::start(controller, activity.clone()))
    } else {
        None
    };
    let diagnostics = diagnostics::Diagnostics::default();
    let services = api::Services {
        diagnostics: diagnostics.clone(),
        live_identity: Some(live_identity.clone()),
        host: if candidate_mode {
            host_info::Info::candidate()
        } else {
            host_info::Info::fixture()
        },
        viewer_audio: if config.viewer_audio {
            Some(capture::Source::new(capture::Mode::Native))
        } else if config.simulated_viewer_audio {
            Some(capture::Source::new(capture::Mode::Simulated))
        } else {
            None
        },
        viewer_backend: if candidate_mode {
            viewer_backend::Backend::native()
        } else {
            viewer_backend::Backend::fixture(config.viewer_port)
        },
        monitors: config
            .windows_monitors
            .then(|| monitors::MonitorHandle::new(activity.clone())),
        bluetooth_radio: tray
            .as_ref()
            .map(|tray| radios::BluetoothControl::new(tray.dispatcher(), activity.clone())),
        credential: credentials.clone(),
        audio: audio_worker.as_ref().map(|worker| worker.handle.clone()),
        controls: controls.clone(),
        power: power_worker.handle.clone(),
    };
    let countdown = tray.as_ref().map(|tray| {
        feedback::Countdown::start(
            power_worker.handle.clone(),
            credentials.clone(),
            tray.dispatcher(),
        )
    });
    let tls = Arc::new(tls);
    let network_manager = network::NetworkManager::start(
        config.network,
        services.clone(),
        identity_pin.clone(),
        tls.clone(),
        config.discovery.then(|| discovery::Identity {
            certificate_fingerprint: leaf_fingerprint.clone(),
            key_pin: identity_pin.clone(),
            pc_name: std::env::var("COMPUTERNAME").unwrap_or_else(|_| "TapMyPC".into()),
        }),
    );
    let endpoint = network::Endpoint {
        network: network_manager.handle.clone(),
        route: network::Route::Loopback,
    };
    let refreshing = network_manager.handle.clone();
    let network_events =
        platform::windows_network_events::NetworkEvents::start(move || refreshing.refresh());
    let firewall = firewall_management::Controller::new(
        if candidate_mode {
            config.pairing_directory.clone()
        } else {
            None
        },
        network_manager.handle.clone(),
        activity.clone(),
    );
    let host_info = services.host.clone();
    let viewer_backend = services.viewer_backend.clone();
    let viewer_setup =
        remote_desktop::Controller::new(candidate_mode, viewer_backend.clone(), activity.clone());
    let app = api::router(services, address.to_string(), &identity_pin, endpoint);
    let acceptor = tokio_rustls::TlsAcceptor::from(tls);
    let fixture_directory = (!candidate_mode).then(|| {
        std::path::Path::new(&args[2])
            .parent()
            .unwrap_or(std::path::Path::new("."))
            .to_owned()
    });
    let dashboard =
        match platform::windows_dashboard::Launcher::new(local_name.clone(), fixture_directory) {
            Ok(launcher) => Some(Arc::new(std::sync::Mutex::new(launcher))),
            Err(error) => {
                activity.publish(controls::notice("Settings", error, "Failed"));
                None
            }
        };
    let slots = Arc::new(Semaphore::new(8));
    let (stream_scope, stream_stop) = streaming::scope();
    let mut tasks = JoinSet::new();
    let local_services = local_ipc::LocalServices {
        diagnostics,
        dashboard_events: tray_events,
        viewer_backend,
        viewer_setup: viewer_setup.clone(),
        firewall: firewall.clone(),
        identity_controller,
        live_identity,
        host: host_info,
        credentials: credentials.clone(),
        audio: audio_worker.as_ref().map(|worker| worker.handle.clone()),
        controls,
        power: power_worker.handle.clone(),
        address: format!("https://{address}"),
        network: network_manager.handle.clone(),
    };
    let local_task = tokio::spawn(local_ipc::serve(
        local_name.clone(),
        local_server,
        local_services,
    ));
    let _rendezvous = match &config.pairing_directory {
        Some(directory) => match runtime_endpoint::Published::new(directory, &local_name) {
            Ok(published) => Some(published),
            Err(error) => {
                activity.publish(controls::notice("Settings", error, "Failed"));
                None
            }
        },
        None => None,
    };
    if !candidate_mode {
        let mut ready = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&args[2])?;
        serde_json::to_writer(
            &mut ready,
            &serde_json::json!({"address": format!("https://{address}"), "localPipe": local_name}),
        )?;
        ready.sync_all()?;
    } else if open_dashboard
        && let Some(launcher) = &dashboard
        && let Err(error) = platform::windows_dashboard::open(launcher.clone()).await
    {
        activity.publish(controls::notice("Settings", error, "Failed"));
    }
    let http_timeout = Duration::from_secs(if config.windows_monitors { 35 } else { 5 });
    let lifetime = async {
        if candidate_mode {
            std::future::pending::<()>().await;
        } else {
            sleep(Duration::from_secs(config.run_seconds)).await;
        }
    };
    tokio::pin!(lifetime);
    loop {
        tokio::select! {
            _ = &mut lifetime => break,
            result = tokio::signal::ctrl_c() => { result?; if !viewer_setup.running() && !firewall.running() { viewer_setup.stop(); firewall.stop(); break; } activity.publish(controls::notice("Remote Desktop setup", "Wait for the Windows setup process to finish before exiting.".into(), "Failed")); },
            Some(event) = activity_receive.recv() => {
                if let Some(tray) = &tray
                    && credentials.show_notifications().await
                    && !((event.title == "Volume" || event.title == "Displays") && event.phase != "Failed") { tray.notify(&event.title,&event.message,&event.phase,credentials.appearance().await); }
            },
            Some(event) = tray_receive.recv() => {
                match event {
                    platform::windows_tray::Event::Resume => { network_manager.handle.resumed(); power_worker.handle.resumed(); }
                    platform::windows_tray::Event::FeedbackUnavailable => { activity.publish(controls::notice("Power timer", "PC countdown could not open. Cancel from the dashboard or phone.".into(), "Failed")); }
                    platform::windows_tray::Event::Exit if !viewer_setup.running() && !firewall.running() && power_worker.handle.begin_exit() => { viewer_setup.stop(); firewall.stop(); break; },
                    _ => {
                        if matches!(event, platform::windows_tray::Event::Exit) {
                            if viewer_setup.running() || firewall.running() { activity.publish(controls::notice("Remote Desktop setup", "Wait for the Windows setup/firewall request to finish before exiting.".into(), "Failed")); } else { power_worker.handle.cancel_exit_notice(); }
                        }
                        if let Some(launcher) = &dashboard && let Err(error) = platform::windows_dashboard::open(launcher.clone()).await { activity.publish(controls::notice("Settings", error, "Failed")); }
                    }
                }
            },
            Some(_) = tasks.join_next(), if !tasks.is_empty() => {},
            incoming = listener.accept() => {
                let (socket, peer) = incoming?;
                let Ok(slot) = slots.clone().try_acquire_owned() else { continue; };
                let acceptor = acceptor.clone();
                let completion = power::ResponseCompletion::default();
                let service = TowerToHyperService::new(app.clone().layer(axum::Extension(completion.clone())).layer(axum::Extension(peer.ip())).layer(axum::Extension(stream_stop.clone())));
                let power = power_worker.handle.clone();
                tasks.spawn(async move {
                    let _completion_guard = power::CompletionGuard { completion: completion.clone(), power: power.clone() };
                    let _slot = slot;
                    let Ok(Ok(tls)) = timeout(Duration::from_secs(3), acceptor.accept(socket)).await else { return; };
                    server::serve_http(tls, service, power, completion, http_timeout).await;
                });
            }
        }
    }
    drop(listener);
    drop(stream_scope);
    if let Some(maintenance) = maintenance {
        maintenance.shutdown().await;
    }
    if let Some(countdown) = countdown {
        countdown.shutdown().await;
    }
    drop(network_events);
    network_manager.shutdown().await;
    local_task.abort();
    let _ = local_task.await;
    tasks.abort_all();
    while tasks.join_next().await.is_some() {}
    drop(app);
    power_worker.shutdown().await;
    if let Some(worker) = audio_worker
        && !worker.shutdown().await
    {
        return Err("Audio worker did not stop cleanly".into());
    }
    drop(tray);
    println!("Host stopped; connection tasks released.");
    Ok(())
}

#[cfg(not(windows))]
fn main() {
    eprintln!("This host fixture currently requires the Windows TLS adapter.");
    std::process::exit(1);
}

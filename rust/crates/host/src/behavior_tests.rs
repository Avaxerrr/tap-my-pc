use crate::{
    controls::Controls,
    pairing::Credentials,
    power::{CompletionGuard, PowerWorker, ResponseCompletion},
};
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use std::sync::Arc;
use tapmypc_core::{authentication::CredentialHash, power::PowerAction};
use tower::ServiceExt;

#[tokio::test]
async fn unapproved_launch_and_unavailable_wake_never_dispatch_or_publish_activity() {
    let controls = Controls::new(false, false, Default::default());
    let activity = controls.activity.clone();
    let worker = PowerWorker::start(controls.clone());
    let app = crate::api::router(
        crate::api::Services {
            diagnostics: Default::default(),
            host: crate::host_info::Info::fixture(),
            live_identity: None,
            viewer_audio: None,
            viewer_backend: crate::viewer_backend::Backend::fixture(None),
            monitors: None,
            bluetooth_radio: None,
            credential: Credentials::Fixture(Arc::new(
                CredentialHash::from_hex(
                    "60e05bd1b195af2f94112fa7197a5c88289058840ce7c6df9693756bc6250f55",
                )
                .unwrap(),
            )),
            audio: None,
            controls,
            power: worker.handle.clone(),
        },
        "127.0.0.1:12345".into(),
        &"1".repeat(64),
        Default::default(),
    );
    for (path, body, expected) in [
        (
            "/api/v1/shortcuts/00000000-0000-0000-0000-000000000000/launch",
            "",
            StatusCode::BAD_REQUEST,
        ),
        (
            "/api/v1/wake",
            r#"{"mac":"invalid"}"#,
            StatusCode::BAD_REQUEST,
        ),
        (
            "/api/v1/wake",
            r#"{"mac":"02:11:22:33:44:55"}"#,
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(path)
                    .header("host", "127.0.0.1:12345")
                    .header("authorization", format!("Bearer {}", "0".repeat(64)))
                    .header("content-type", "application/json")
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), expected);
    }
    for _ in 0..120 {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/status")
                    .header("host", "127.0.0.1:12345")
                    .header("authorization", format!("Bearer {}", "0".repeat(64)))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        if response.status() == StatusCode::TOO_MANY_REQUESTS {
            let retry: u64 = response.headers()["retry-after"]
                .to_str()
                .unwrap()
                .parse()
                .unwrap();
            assert!((1..=60).contains(&retry));
        }
    }
    let limited = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/status")
                .header("host", "127.0.0.1:12345")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(limited.headers().contains_key("retry-after"));
    assert!(activity.recent().is_empty());
    worker.shutdown().await;
}

#[tokio::test]
async fn cancellation_immediate_completion_and_response_abort_are_safe() {
    let controls = Controls::new(true, true, Default::default());
    let activity = controls.activity.clone();
    let worker = PowerWorker::start(controls);
    let p = worker.handle.schedule(PowerAction::Lock, 3).unwrap();
    assert!(worker.handle.cancel(p.id));
    tokio::time::sleep(std::time::Duration::from_millis(3100)).await;
    assert!(!activity.recent().iter().any(|n| n.phase == "Running"));
    let (id, _) = worker.handle.prepare(PowerAction::Lock).unwrap();
    let completion = ResponseCompletion::default();
    *completion.0.lock().unwrap() = Some(id);
    drop(CompletionGuard {
        completion,
        power: worker.handle.clone(),
    });
    let (id, _) = worker.handle.prepare(PowerAction::Lock).unwrap();
    assert!(!activity.recent().iter().any(|n| n.phase == "Running"));
    let mut completed = worker.handle.subscribe();
    worker.handle.complete(id, true);
    tokio::time::timeout(std::time::Duration::from_secs(2), completed.changed())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        activity
            .recent()
            .iter()
            .filter(|n| n.phase == "Running")
            .count(),
        1
    );
    worker.handle.complete(id, true);
    assert_eq!(
        activity
            .recent()
            .iter()
            .filter(|n| n.phase == "Running")
            .count(),
        1
    );
    let p = worker.handle.schedule(PowerAction::Lock, 3).unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(3200)).await;
    assert!(!worker.handle.cancel(p.id));
    assert!(worker.handle.state().pending.is_none());
    assert_eq!(
        activity
            .recent()
            .iter()
            .filter(|n| n.phase == "Running")
            .count(),
        2
    );
    worker.shutdown().await;
}

#[tokio::test]
async fn cookie_migration_flags_origin_bearer_precedence_and_forgetting() {
    let controls = Controls::new(false, false, Default::default());
    let power = PowerWorker::start(controls.clone());
    let credential = CredentialHash::from_hex(
        "60e05bd1b195af2f94112fa7197a5c88289058840ce7c6df9693756bc6250f55",
    )
    .unwrap();
    let app = crate::api::router(
        crate::api::Services {
            diagnostics: Default::default(),
            host: crate::host_info::Info::fixture(),
            live_identity: None,
            viewer_audio: None,
            viewer_backend: crate::viewer_backend::Backend::fixture(None),
            monitors: None,
            bluetooth_radio: None,
            credential: Credentials::Fixture(Arc::new(credential)),
            audio: None,
            controls,
            power: power.handle.clone(),
        },
        "127.0.0.1:12345".into(),
        &"1".repeat(64),
        Default::default(),
    );
    let token = "0".repeat(64);
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/browser/session")
                .header("host", "127.0.0.1:12345")
                .header("origin", "https://127.0.0.1:12345")
                .header("x-tapmypc-browser", "1")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let cookie = response.headers()["set-cookie"]
        .to_str()
        .unwrap()
        .to_owned();
    for flag in [
        "__Host-TapMyPC-",
        "Path=/",
        "Secure",
        "HttpOnly",
        "SameSite=Strict",
        "Max-Age=31536000",
    ] {
        assert!(cookie.contains(flag));
    }
    assert!(!cookie.contains("Domain="));
    let json: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
    assert!(json.get("token").is_none());
    let cookie = cookie.split(';').next().unwrap();
    for (browser, auth, origin, expected) in [
        (true, None, None, 200),
        (false, None, None, 401),
        (true, Some("Bearer bad"), None, 401),
        (true, None, Some("https://evil.test"), 403),
    ] {
        let mut request = Request::builder()
            .uri("/api/v1/status")
            .header("host", "127.0.0.1:12345")
            .header("cookie", cookie);
        if browser {
            request = request.header("x-tapmypc-browser", "1");
        }
        if let Some(auth) = auth {
            request = request.header("authorization", auth);
        }
        if let Some(origin) = origin {
            request = request.header("origin", origin);
        }
        let response = app
            .clone()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status().as_u16(), expected);
    }
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/api/v1/browser/session")
                .header("host", "127.0.0.1:12345")
                .header("cookie", cookie)
                .header("x-tapmypc-browser", "1")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/api/v1/browser/session")
                .header("host", "127.0.0.1:12345")
                .header("origin", "https://127.0.0.1:12345")
                .header("cookie", cookie)
                .header("x-tapmypc-browser", "1")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        response.headers()["set-cookie"]
            .to_str()
            .unwrap()
            .contains("Max-Age=0")
    );
    let response = app
        .oneshot(
            Request::builder()
                .uri("/")
                .header("host", "127.0.0.1:12345")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(response.headers().contains_key("content-security-policy"));
    power.shutdown().await;
}

#[tokio::test]
async fn native_pairing_returns_connection_hints_for_manual_and_qr_enrollment() {
    let root = tempfile::tempdir().unwrap();
    let store =
        crate::storage::FileStore::initialize(&root.path().join("pairing"), &"1".repeat(64))
            .unwrap();
    let paired = tapmypc_core::pairing::Pairing::load(store).unwrap();
    let credentials = Credentials::Paired(Arc::new(std::sync::Mutex::new(paired)));
    let controls = Controls::new(false, false, Default::default());
    let power = PowerWorker::start(controls.clone());
    let app = crate::api::router(
        crate::api::Services {
            diagnostics: Default::default(),
            host: crate::host_info::Info::fixture(),
            live_identity: None,
            viewer_audio: None,
            viewer_backend: crate::viewer_backend::Backend::fixture(None),
            monitors: None,
            bluetooth_radio: None,
            credential: credentials.clone(),
            audio: None,
            controls,
            power: power.handle.clone(),
        },
        "127.0.0.1:12345".into(),
        &"1".repeat(64),
        Default::default(),
    );
    for (path, field) in [("/api/v1/pair", "code"), ("/api/v1/pair/qr", "secret")] {
        let invite = credentials
            .local(crate::pairing::LocalCommand::OpenPairing)
            .await
            .unwrap();
        let body =
            serde_json::json!({field:invite["invitation"][field],"name":"Hint contract test"});
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(path)
                    .header("host", "127.0.0.1:12345")
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let value: serde_json::Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
        assert_eq!(value["token"].as_str().unwrap().len(), 64);
        // A loopback fixture has no LAN hints, but keeps the same object/field shape as C#.
        let hints = &value["networkConnection"];
        assert!(
            hints.is_object(),
            "pairing must not discard the network snapshot"
        );
        for field in [
            "localAddress",
            "tailscaleAddress",
            "wakeOnLan",
            "localAdapterKind",
            "localCandidates",
        ] {
            assert!(hints.get(field).is_some(), "missing hint field {field}");
        }
        assert!(!value.to_string().contains("tokenHash"));
    }
    power.shutdown().await;
}

#[tokio::test]
async fn stalled_audio_keeps_status_available_and_returns_an_explicit_timeout_for_changes() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tapmypc_core::audio::{AudioController, AudioError, AudioState};
    struct Audio(Arc<AtomicUsize>);
    impl AudioController for Audio {
        fn read(&mut self) -> Result<AudioState, AudioError> {
            Ok(AudioState {
                volume: 20,
                muted: false,
            })
        }
        fn set_volume(&mut self, _: i32) -> Result<(), AudioError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }
    let writes = Arc::new(AtomicUsize::new(0));
    let counter = writes.clone();
    let (release, wait) = std::sync::mpsc::channel();
    let audio = crate::audio::AudioWorker::start(move || {
        wait.recv().unwrap();
        Ok(((), Audio(counter)))
    })
    .unwrap();
    let controls = Controls::new(false, false, Default::default());
    let power = PowerWorker::start(controls.clone());
    let app = crate::api::router(
        crate::api::Services {
            diagnostics: Default::default(),
            host: crate::host_info::Info::fixture(),
            live_identity: None,
            viewer_audio: None,
            viewer_backend: crate::viewer_backend::Backend::fixture(None),
            monitors: None,
            bluetooth_radio: None,
            credential: Credentials::Fixture(Arc::new(
                CredentialHash::from_hex(
                    "60e05bd1b195af2f94112fa7197a5c88289058840ce7c6df9693756bc6250f55",
                )
                .unwrap(),
            )),
            audio: Some(audio.handle.clone()),
            controls,
            power: power.handle.clone(),
        },
        "127.0.0.1:12345".into(),
        &"1".repeat(64),
        Default::default(),
    );
    let request = |method, path, body: &str| {
        Request::builder()
            .method(method)
            .uri(path)
            .header("host", "127.0.0.1:12345")
            .header("authorization", format!("Bearer {}", "0".repeat(64)))
            .header("content-type", "application/json")
            .body(Body::from(body.to_owned()))
            .unwrap()
    };
    let (status, change) = tokio::join!(
        app.clone().oneshot(request("GET", "/api/v1/status", "")),
        app.oneshot(request("PUT", "/api/v1/audio/volume", r#"{"volume":30}"#))
    );
    release.send(()).unwrap();
    assert!(audio.shutdown().await);
    power.shutdown().await;
    let status = status.unwrap();
    let change = change.unwrap();
    assert_eq!(status.status(), StatusCode::OK);
    let status: serde_json::Value =
        serde_json::from_slice(&to_bytes(status.into_body(), 4096).await.unwrap()).unwrap();
    assert!(status["audio"].is_null());
    assert_eq!(status["capabilities"]["audio"], false);
    assert_eq!(change.status(), StatusCode::GATEWAY_TIMEOUT);
    let bytes = to_bytes(change.into_body(), 4096).await.unwrap();
    let message = std::str::from_utf8(&bytes).unwrap();
    assert!(message.contains("may still finish") && message.contains("no automatic retry"));
    assert_eq!(writes.load(Ordering::SeqCst), 0);
}

#[test]
fn resume_listener_cancellation_cannot_orphan_a_power_dispatch() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    runtime.block_on(async {
        let controls = Controls::new(true, true, Default::default());
        let activity = controls.activity.clone();
        let worker = PowerWorker::start(controls.clone());
        for (index, action) in [PowerAction::Sleep, PowerAction::Hibernate]
            .into_iter()
            .enumerate()
        {
            // Occupy the native executor, modeling a suspend call that has not
            // returned yet. The actual test controls are simulated throughout.
            let (release, gate) = std::sync::mpsc::channel();
            let (started, ready) = tokio::sync::oneshot::channel();
            let blocker = tokio::task::spawn_blocking(move || {
                let _ = started.send(());
                let _ = gate.recv();
            });
            ready.await.unwrap();
            let (id, _) = worker.handle.prepare(action).unwrap();
            let handle = worker.handle.clone();
            let connection = tokio::spawn(async move {
                handle.complete(id, true);
                std::future::pending::<()>().await;
            });
            tokio::time::timeout(std::time::Duration::from_secs(2), async {
                while activity
                    .recent()
                    .iter()
                    .filter(|n| {
                        n.phase == "Running" && (n.title == "Sleep" || n.title == "Hibernate")
                    })
                    .count()
                    <= index
                {
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap();
            connection.abort();
            let _ = connection.await;
            worker.handle.resumed();
            let still_busy = matches!(
                worker.handle.prepare(PowerAction::Lock),
                Err(tapmypc_core::power::PowerError::Busy)
            );
            let mut completed = worker.handle.subscribe();
            release.send(()).unwrap();
            blocker.await.unwrap();
            tokio::time::timeout(std::time::Duration::from_secs(2), completed.changed())
                .await
                .unwrap()
                .unwrap();
            assert!(
                still_busy,
                "resume must not prematurely release a running dispatch"
            );
            let (next, _) = worker
                .handle
                .prepare(PowerAction::Lock)
                .expect("power dispatcher must be available after native completion");
            worker.handle.abandon(next);
            controls
                .run(crate::controls::Operation::Media(
                    crate::controls::MediaAction::PlayPause,
                ))
                .await
                .expect("the ordinary command gate must also be released");
            worker.handle.complete(id, true); // An old handoff cannot replay power.
        }
        assert_eq!(
            activity
                .recent()
                .iter()
                .filter(|n| n.phase == "Running" && (n.title == "Sleep" || n.title == "Hibernate"))
                .count(),
            2
        );
        worker.shutdown().await;
    });
}

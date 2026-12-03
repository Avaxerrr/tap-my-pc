use crate::pairing::Credentials;
use axum::{
    Extension, Json, Router,
    extract::{DefaultBodyLimit, Path, Request, State, rejection::JsonRejection},
    http::StatusCode,
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
};
use std::sync::{Arc, Mutex};
use tapmypc_core::status::Capabilities;

struct ApiState {
    diagnostics: crate::diagnostics::Diagnostics,
    live_identity: Option<crate::live_identity::Live>,
    host: crate::host_info::Info,
    viewer_audio: Option<crate::capture::Source>,
    viewer_backend: crate::viewer_backend::Backend,
    monitors: Option<crate::monitors::MonitorHandle>,
    bluetooth_radio: Option<crate::radios::BluetoothControl>,
    credential: Credentials,
    authority: String,
    audio: Option<crate::audio::AudioHandle>,
    controls: crate::controls::Controls,
    power: crate::power::PowerHandle,
    cookie_name: String,
    rate: Mutex<crate::request_policy::RateLimits>,
    endpoint: crate::network::Endpoint,
}

#[derive(Clone)]
pub struct Services {
    pub diagnostics: crate::diagnostics::Diagnostics,
    pub live_identity: Option<crate::live_identity::Live>,
    pub host: crate::host_info::Info,
    pub viewer_audio: Option<crate::capture::Source>,
    pub viewer_backend: crate::viewer_backend::Backend,
    pub monitors: Option<crate::monitors::MonitorHandle>,
    pub bluetooth_radio: Option<crate::radios::BluetoothControl>,
    pub credential: Credentials,
    pub audio: Option<crate::audio::AudioHandle>,
    pub controls: crate::controls::Controls,
    pub power: crate::power::PowerHandle,
}

pub fn router(
    services: Services,
    authority: String,
    identity_pin: &str,
    endpoint: crate::network::Endpoint,
) -> Router {
    let Services {
        diagnostics,
        live_identity,
        host,
        viewer_audio,
        viewer_backend,
        monitors,
        bluetooth_radio,
        credential,
        audio,
        controls,
        power,
    } = services;
    let cookie_name = format!(
        "__Host-TapMyPC-{}-{}",
        &identity_pin[..24],
        authority.rsplit(':').next().unwrap_or("0")
    );
    let state = Arc::new(ApiState {
        diagnostics,
        live_identity,
        host,
        viewer_audio,
        viewer_backend,
        monitors,
        bluetooth_radio,
        credential,
        authority,
        audio,
        controls,
        power,
        cookie_name,
        rate: Mutex::new(Default::default()),
        endpoint,
    });
    Router::new()
        .route("/api/v1/status", get(status))
        .route("/api/v1/remote-desktop", get(viewer::connect))
        .route("/api/v1/remote-desktop/audio", get(viewer_audio::connect))
        .route("/api/v1/monitoring", get(monitoring))
        .route("/api/v1/monitors", get(list_monitors))
        .route("/api/v1/monitors/brightness", put(monitor_brightness))
        .route("/api/v1/monitors/power", put(monitor_power))
        .route("/api/v1/wake", post(wake))
        .route("/api/v1/audio/volume", put(set_volume))
        .route("/api/v1/audio/mute", put(set_mute))
        .route("/api/v1/audio/outputs", get(audio_outputs))
        .route("/api/v1/audio/output", put(select_output))
        .route("/api/v1/shortcuts", get(shortcuts))
        .route("/api/v1/shortcuts/{id}/launch", post(launch_shortcut))
        .route("/api/v1/bluetooth", put(set_bluetooth))
        .route("/api/v1/audio/step", post(step_volume))
        .route("/api/v1/media", post(media))
        .route("/api/v1/display/off", post(display_off))
        .route("/api/v1/power", post(power_request))
        .route("/api/v1/power/{id}", delete(cancel_power))
        .route("/api/v1/pair", post(pair_manual))
        .route("/api/v1/pair/qr", post(pair_qr))
        .merge(browser::routes())
        .route(
            "/",
            get(|| async {
                axum::response::Html(include_str!("../../../../assets/web/index.html"))
            }),
        )
        .route(
            "/app.js",
            get(|| async {
                (
                    [("content-type", "text/javascript; charset=utf-8")],
                    include_str!("../../../../assets/web/app.js"),
                )
            }),
        )
        .route(
            "/styles.css",
            get(|| async {
                (
                    [("content-type", "text/css; charset=utf-8")],
                    include_str!("../../../../assets/web/styles.css"),
                )
            }),
        )
        .fallback(|| async {
            (
                StatusCode::NOT_FOUND,
                Json(serde_json::json!({"error":"Not implemented in fixture"})),
            )
        })
        .layer(DefaultBodyLimit::max(4096))
        .layer(middleware::from_fn(body_deadline))
        .layer(middleware::from_fn_with_state(state.clone(), authenticate))
        .layer(middleware::from_fn_with_state(state.clone(), policy))
        .with_state(state)
}
impl ApiState {
    fn cookie_name(&self) -> String {
        self.live_identity.as_ref().map_or_else(
            || self.cookie_name.clone(),
            |identity| identity.cookie_name(&self.authority),
        )
    }
}

async fn authenticate(
    State(state): State<Arc<ApiState>>,
    mut request: Request,
    next: Next,
) -> Response {
    let headers = request.headers();
    let enrollment = matches!(
        request.uri().path(),
        "/api/v1/pair" | "/api/v1/pair/qr" | "/api/v1/browser/pair"
    );
    let token = if headers.contains_key("authorization") {
        if headers.get_all("authorization").iter().count() != 1 {
            None
        } else {
            headers
                .get("authorization")
                .and_then(|h| h.to_str().ok())
                .and_then(|s| s.strip_prefix("Bearer "))
                .map(str::to_owned)
        }
    } else {
        browser::credential(&state, &request)
    };
    let public = !request.uri().path().starts_with("/api") || enrollment;
    let client = if public {
        None
    } else {
        match token {
            Some(token) => state.credential.authenticate(token).await,
            None => None,
        }
    };
    if !public && client.is_none() {
        return (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({"error":"Unauthorized"})),
        )
            .into_response();
    }
    if let Some(client) = client {
        request.extensions_mut().insert(AuthenticatedClient(client));
    }
    if !state.endpoint.allowed().await {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({"error":"This network is not currently authorized."})),
        )
            .into_response();
    }
    if let Some(client) = client {
        use tapmypc_core::presence::Transport;
        let transport = match &state.endpoint.route {
            crate::network::Route::Bluetooth => Transport::Bluetooth,
            crate::network::Route::Tailscale { .. } => Transport::Tailscale,
            _ => Transport::WiFi,
        };
        if !state.credential.seen(client, transport).await {
            return StatusCode::UNAUTHORIZED.into_response();
        }
    }
    next.run(request).await
}

mod browser;
mod viewer;
mod viewer_audio;
async fn body_deadline(request: Request, next: Next) -> Response {
    let (parts, body) = request.into_parts();
    match tokio::time::timeout(
        std::time::Duration::from_secs(30),
        axum::body::to_bytes(body, 4096),
    )
    .await
    {
        Ok(Ok(bytes)) => {
            next.run(Request::from_parts(parts, axum::body::Body::from(bytes)))
                .await
        }
        Ok(Err(_)) => (
            StatusCode::PAYLOAD_TOO_LARGE,
            "Request body exceeds limit or is incomplete",
        )
            .into_response(),
        Err(_) => (
            StatusCode::REQUEST_TIMEOUT,
            [("connection", "close")],
            "Request body timed out",
        )
            .into_response(),
    }
}

#[derive(Clone, Copy)]
struct AuthenticatedClient(uuid::Uuid);
async fn policy(State(state): State<Arc<ApiState>>, request: Request, next: Next) -> Response {
    use axum::http::HeaderValue;
    let started = std::time::Instant::now();
    let operation = match request.uri().path() {
        "/api/v1/status" => Some("Status"),
        "/api/v1/pair" | "/api/v1/pair/qr" | "/api/v1/browser/pair" => Some("Pairing"),
        _ => None,
    };
    let request_id = operation.map(|_| {
        request
            .headers()
            .get("x-tapmypc-request-id")
            .and_then(|h| h.to_str().ok())
            .filter(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|s| uuid::Uuid::parse_str(s).ok())
            .unwrap_or_else(uuid::Uuid::new_v4)
    });
    let route = match state.endpoint.route {
        crate::network::Route::Bluetooth => "Bluetooth",
        crate::network::Route::Tailscale { .. } => "Tailscale",
        crate::network::Route::Lan { .. } => "WiFi",
        _ => "Loopback",
    };
    if let (Some(operation), Some(id)) = (operation, request_id) {
        state.diagnostics.received(route, operation, id);
    }
    let expected_origin = format!("https://{}", state.authority);
    let bluetooth = matches!(state.endpoint.route, crate::network::Route::Bluetooth);
    let origin_ok = request.headers().get_all("origin").iter().count() <= 1
        && request
            .headers()
            .get("origin")
            .is_none_or(|value| value == expected_origin.as_str());
    let host_ok = request.headers().get_all("host").iter().count() == 1
        && request
            .headers()
            .get("host")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|host| {
                if bluetooth {
                    host.parse::<std::net::SocketAddr>().is_ok_and(|address| {
                        address.ip() == std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)
                            && address.port() != 0
                    })
                } else {
                    host == state.authority
                }
            });
    let size_ok = request
        .headers()
        .get("content-length")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .is_none_or(|length| length <= 4096);
    let status = if bluetooth
        && (request.headers().contains_key("origin")
            || request.uri().path().starts_with("/api/v1/pair")
            || request.uri().path().starts_with("/api/v1/browser"))
    {
        Some(StatusCode::FORBIDDEN)
    } else if !host_ok {
        Some(StatusCode::BAD_REQUEST)
    } else if !origin_ok {
        Some(StatusCode::FORBIDDEN)
    } else if request.uri().to_string().len() > 2048 || !size_ok {
        Some(StatusCode::PAYLOAD_TOO_LARGE)
    } else {
        None
    };
    let mut response = if let Some(status) = status {
        (
            status,
            Json(serde_json::json!({"error":"Request violates host, origin or size policy"})),
        )
            .into_response()
    } else {
        let peer = request
            .extensions()
            .get::<std::net::IpAddr>()
            .copied()
            .unwrap_or(std::net::Ipv4Addr::LOCALHOST.into());
        let enrollment = matches!(
            request.uri().path(),
            "/api/v1/pair" | "/api/v1/pair/qr" | "/api/v1/browser/pair"
        );
        let (allowed, retry_after) = {
            let mut rate = state.rate.lock().unwrap_or_else(|e| e.into_inner());
            let allowed = rate.allow(peer, enrollment);
            (allowed, rate.retry_after(peer, enrollment).to_string())
        };
        if !allowed {
            (
                StatusCode::TOO_MANY_REQUESTS,
                [("retry-after", retry_after)],
                Json(serde_json::json!({"error":"Too many requests. Wait briefly and try again."})),
            )
                .into_response()
        } else {
            next.run(request).await
        }
    };
    if let Some(id) = request_id {
        response.headers_mut().insert(
            "x-tapmypc-request-id",
            HeaderValue::from_str(&id.simple().to_string()).expect("UUID is a valid header"),
        );
        state.diagnostics.record(
            route,
            operation.expect("tracked operation"),
            id,
            response.status().as_u16(),
            started.elapsed().as_millis(),
        );
    }
    for (name, value) in [
        ("cache-control", "no-store"),
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", "no-referrer"),
        (
            "content-security-policy",
            "default-src 'self'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self' data:; frame-ancestors 'none'; form-action 'self'",
        ),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

#[derive(serde::Deserialize)]
struct ManualPair {
    code: Option<String>,
    name: Option<String>,
}
#[derive(serde::Deserialize)]
struct QrPair {
    secret: String,
    name: String,
}
async fn pair_manual(
    State(state): State<Arc<ApiState>>,
    body: Result<Json<ManualPair>, JsonRejection>,
) -> Response {
    match body {
        Ok(Json(body)) => {
            redeem(
                &state,
                body.code.unwrap_or_default(),
                body.name.unwrap_or_default(),
                false,
            )
            .await
        }
        Err(_) => bad_pair_body(),
    }
}
async fn pair_qr(
    State(state): State<Arc<ApiState>>,
    body: Result<Json<QrPair>, JsonRejection>,
) -> Response {
    match body {
        Ok(Json(body)) => redeem(&state, body.secret, body.name, true).await,
        Err(_) => bad_pair_body(),
    }
}
fn bad_pair_body() -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(serde_json::json!({"error":"Invalid pairing request"})),
    )
        .into_response()
}
async fn redeem(state: &ApiState, supplied: String, name: String, qr: bool) -> Response {
    match state.credential.redeem(supplied, name, qr).await {
        Ok(token) => {
            Json(serde_json::json!({"token":token,"networkConnection":state.endpoint.network.snapshot()})).into_response()
        }
        Err(error) => pairing_error(error),
    }
}
fn pairing_error(error: tapmypc_core::pairing::PairingError) -> Response {
    use tapmypc_core::pairing::PairingError;
    let (code, message) = match error {
        PairingError::InvalidName => (
            StatusCode::BAD_REQUEST,
            "Device name must be 1–60 characters without control characters.",
        ),
        PairingError::Unauthorized => (
            StatusCode::UNAUTHORIZED,
            "Open a new pairing window on the PC or check the supplied code.",
        ),
        PairingError::Locked | PairingError::Full => (
            StatusCode::CONFLICT,
            "Pairing is locked or the client limit has been reached.",
        ),
        _ => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Pairing state could not be saved; existing state has been preserved.",
        ),
    };
    (code, Json(serde_json::json!({"error":message}))).into_response()
}

async fn status(
    State(state): State<Arc<ApiState>>,
    Extension(client): Extension<AuthenticatedClient>,
) -> Json<serde_json::Value> {
    let permissions = state.credential.streaming_permissions(client.0).await;
    let viewer = state.viewer_backend.availability().await;
    let desktop = viewer.supported
        && !matches!(state.endpoint.route, crate::network::Route::Bluetooth)
        && permissions.0;
    let (audio, _) = match &state.audio {
        Some(handle) => handle.read().await.unwrap_or_default(),
        None => (None, vec![]),
    };
    let bluetooth = match &state.bluetooth_radio {
        Some(controller) => controller.read().await,
        None => Default::default(),
    };
    let mut capabilities = Capabilities::unavailable();
    capabilities.audio = audio.is_some();
    capabilities.media = state.controls.enabled;
    capabilities.display = state.controls.enabled;
    (capabilities.sleep, capabilities.hibernate) = state.controls.power_capabilities();
    Json(serde_json::json!({
        "serverVersion": state.host.version,
        "pcName": state.host.name,
        "capabilities": capabilities,
        "wakeRelayAvailable": state.endpoint.network.snapshot().wake_on_lan.is_some()&&!matches!(state.endpoint.route,crate::network::Route::Bluetooth),
        "bluetooth": bluetooth,
        "bluetoothConnection": state.endpoint.network.bluetooth(), "networkConnection": state.endpoint.network.snapshot(),
        "remoteDesktopEnabled": desktop, "remoteDesktopAudioEnabled": if desktop { Some(state.viewer_audio.is_some() && permissions.1) } else { None },
        "remoteDesktopRevision": if desktop { Some(viewer.revision) } else { None }, "supportsImmediatePower": state.controls.enabled,
        "audio": audio, "scheduler": state.power.state(),
        "activity": state.controls.activity.recent(),
        "serverTime": time::OffsetDateTime::now_utc().format(&time::format_description::well_known::Rfc3339).expect("UTC time formatting")
    }))
}

#[derive(serde::Deserialize)]
struct VolumeRequest {
    volume: i32,
}

#[derive(serde::Deserialize)]
struct MuteRequest {
    muted: bool,
}
#[derive(serde::Deserialize)]
struct BluetoothRequest {
    enabled: bool,
}
async fn set_bluetooth(
    State(state): State<Arc<ApiState>>,
    body: Result<Json<BluetoothRequest>, JsonRejection>,
) -> Response {
    if matches!(state.endpoint.route, crate::network::Route::Bluetooth) {
        return (StatusCode::UNPROCESSABLE_ENTITY,Json(serde_json::json!({"error":"Use a network connection to change the Bluetooth radio."}))).into_response();
    }
    let Json(body) = match body {
        Ok(body) => body,
        Err(error) => return invalid_body(error),
    };
    let Some(controller) = &state.bluetooth_radio else {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({"error":"Bluetooth control is unavailable."})),
        )
            .into_response();
    };
    match controller.set(body.enabled).await {
        Ok((feedback, bluetooth)) => {
            Json(serde_json::json!({"accepted":true,"feedback":feedback,"bluetooth":bluetooth}))
                .into_response()
        }
        Err(error) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({"error":error})),
        )
            .into_response(),
    }
}
#[derive(serde::Deserialize)]
struct MediaRequest {
    action: crate::controls::MediaAction,
}
#[derive(serde::Deserialize)]
struct StepRequest {
    direction: crate::controls::Direction,
}
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct PowerRequest {
    action: tapmypc_core::power::PowerAction,
    delay_seconds: i32,
    confirmed: bool,
}
fn invalid_body(error: JsonRejection) -> Response {
    (
        if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
            StatusCode::PAYLOAD_TOO_LARGE
        } else {
            StatusCode::BAD_REQUEST
        },
        Json(serde_json::json!({"error":"Invalid command request"})),
    )
        .into_response()
}
async fn monitoring() -> Json<serde_json::Value> {
    let snapshot = crate::monitoring::read().await;
    let stale = snapshot
        .as_ref()
        .is_some_and(|s| s.stale(time::OffsetDateTime::now_utc()));
    Json(serde_json::json!({"snapshot":snapshot,"stale":stale}))
}
fn monitor_error(error: tapmypc_core::monitors::MonitorError) -> Response {
    use tapmypc_core::monitors::MonitorError;
    let (status, message) = match error {
        MonitorError::InvalidRequest => (
            StatusCode::BAD_REQUEST,
            "Invalid monitor or brightness".to_owned(),
        ),
        MonitorError::Unavailable => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "Monitor control is unavailable".to_owned(),
        ),
        MonitorError::Busy => (
            StatusCode::SERVICE_UNAVAILABLE,
            "Monitor control is busy. Refresh shortly.".to_owned(),
        ),
        MonitorError::TimedOut => (
            StatusCode::GATEWAY_TIMEOUT,
            "Windows monitor control did not respond in time. A request already running may still finish. Refresh devices before sending another change; no automatic retry was sent.".to_owned(),
        ),
        MonitorError::Failed(message) => (StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    (status, Json(serde_json::json!({"error":message}))).into_response()
}
async fn list_monitors(State(state): State<Arc<ApiState>>) -> Response {
    let Some(monitors) = &state.monitors else {
        return Json(serde_json::json!([])).into_response();
    };
    match monitors.list().await {
        Ok(items) => Json(items).into_response(),
        Err(error) => monitor_error(error),
    }
}
#[derive(serde::Deserialize)]
struct BrightnessRequest {
    id: String,
    brightness: i32,
}
#[derive(serde::Deserialize)]
struct MonitorPowerRequest {
    id: String,
    enabled: bool,
}
async fn monitor_brightness(
    State(state): State<Arc<ApiState>>,
    body: Result<Json<BrightnessRequest>, JsonRejection>,
) -> Response {
    let Json(body) = match body {
        Ok(body) => body,
        Err(error) => return invalid_body(error),
    };
    let Some(monitors) = &state.monitors else {
        return monitor_error(tapmypc_core::monitors::MonitorError::Unavailable);
    };
    match monitors
        .change(
            body.id,
            tapmypc_core::monitors::Change::Brightness(body.brightness),
        )
        .await
    {
        Ok(feedback) => {
            Json(serde_json::json!({"accepted":true,"feedback":feedback})).into_response()
        }
        Err(error) => monitor_error(error),
    }
}
async fn monitor_power(
    State(state): State<Arc<ApiState>>,
    body: Result<Json<MonitorPowerRequest>, JsonRejection>,
) -> Response {
    let Json(body) = match body {
        Ok(body) => body,
        Err(error) => return invalid_body(error),
    };
    let Some(monitors) = &state.monitors else {
        return monitor_error(tapmypc_core::monitors::MonitorError::Unavailable);
    };
    match monitors
        .change(body.id, tapmypc_core::monitors::Change::Power(body.enabled))
        .await
    {
        Ok(feedback) => {
            Json(serde_json::json!({"accepted":true,"feedback":feedback})).into_response()
        }
        Err(error) => monitor_error(error),
    }
}
#[derive(serde::Deserialize)]
struct WakeRequest {
    mac: String,
}
async fn wake(
    State(state): State<Arc<ApiState>>,
    body: Result<Json<WakeRequest>, JsonRejection>,
) -> Response {
    let Json(body) = match body {
        Ok(body) => body,
        Err(error) => return invalid_body(error),
    };
    match crate::wake::send(&state.endpoint, &state.controls.activity, &body.mac).await {
        Ok(feedback) => {
            Json(serde_json::json!({"accepted":true,"feedback":feedback})).into_response()
        }
        Err(error) => {
            use crate::wake::WakeError;
            let (status, message) = match error {
                WakeError::Invalid(message) => (StatusCode::BAD_REQUEST, message),
                WakeError::Unavailable(message) => {
                    (StatusCode::UNPROCESSABLE_ENTITY, message.to_owned())
                }
                WakeError::Failed => (
                    StatusCode::SERVICE_UNAVAILABLE,
                    "Wake packet could not be sent.".to_owned(),
                ),
            };
            (status, Json(serde_json::json!({"error":message}))).into_response()
        }
    }
}

async fn set_mute(
    State(state): State<Arc<ApiState>>,
    body: Result<Json<MuteRequest>, JsonRejection>,
) -> Response {
    let Json(body) = match body {
        Ok(body) => body,
        Err(error) => return invalid_body(error),
    };
    let Some(handle) = &state.audio else {
        return audio_error(tapmypc_core::audio::AudioError::Unavailable);
    };
    match handle.set_mute(body.muted).await {
        Ok(feedback) => {
            Json(serde_json::json!({"accepted":true,"feedback":feedback})).into_response()
        }
        Err(error) => audio_error(error),
    }
}
async fn media(
    State(state): State<Arc<ApiState>>,
    body: Result<Json<MediaRequest>, JsonRejection>,
) -> Response {
    match body {
        Ok(Json(body)) => control(&state, crate::controls::Operation::Media(body.action)).await,
        Err(error) => invalid_body(error),
    }
}
async fn step_volume(
    State(state): State<Arc<ApiState>>,
    body: Result<Json<StepRequest>, JsonRejection>,
) -> Response {
    match body {
        Ok(Json(body)) => control(&state, crate::controls::Operation::Step(body.direction)).await,
        Err(error) => invalid_body(error),
    }
}
async fn display_off(State(state): State<Arc<ApiState>>) -> Response {
    control(&state, crate::controls::Operation::DisplayOff).await
}
async fn control(state: &ApiState, operation: crate::controls::Operation) -> Response {
    match state.controls.run(operation).await {
        Ok(feedback) => {
            Json(serde_json::json!({"accepted":true,"feedback":feedback})).into_response()
        }
        Err(error) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({"error":error})),
        )
            .into_response(),
    }
}
fn power_error(error: tapmypc_core::power::PowerError) -> Response {
    use tapmypc_core::power::PowerError;
    let (code, message) = match error {
        PowerError::Busy => (
            StatusCode::CONFLICT,
            "Cancel the existing timer first, or wait for the current power request.",
        ),
        PowerError::InvalidDelay => (
            StatusCode::BAD_REQUEST,
            "Delay must be 3-86400 seconds; shutdown/restart require at least 10 seconds.",
        ),
        PowerError::Unavailable => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "This power state is unavailable.",
        ),
    };
    (code, Json(serde_json::json!({"error":message}))).into_response()
}
async fn power_request(
    State(state): State<Arc<ApiState>>,
    completion: Option<Extension<crate::power::ResponseCompletion>>,
    body: Result<Json<PowerRequest>, JsonRejection>,
) -> Response {
    let Json(body) = match body {
        Ok(body) => body,
        Err(error) => return invalid_body(error),
    };
    if !body.confirmed {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error":"Confirm the power action first."})),
        )
            .into_response();
    }
    if body.delay_seconds == 0 {
        let Some(Extension(completion)) = completion else {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(serde_json::json!({"error":"Response completion is unavailable."})),
            )
                .into_response();
        };
        match state.power.prepare(body.action) {
            Ok((id, feedback)) => {
                *completion.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(id);
                (
                    StatusCode::ACCEPTED,
                    [("connection", "close")],
                    Json(serde_json::json!({"accepted":true,"feedback":feedback})),
                )
                    .into_response()
            }
            Err(error) => power_error(error),
        }
    } else {
        match state.power.schedule(body.action, body.delay_seconds) {
            Ok(pending) => (StatusCode::ACCEPTED, Json(pending)).into_response(),
            Err(error) => power_error(error),
        }
    }
}
async fn cancel_power(State(state): State<Arc<ApiState>>, Path(id): Path<uuid::Uuid>) -> Response {
    if state.power.cancel(id) {
        Json(serde_json::json!({"canceled":true})).into_response()
    } else {
        (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({"error":"Timer is no longer pending."})),
        )
            .into_response()
    }
}

async fn set_volume(
    State(state): State<Arc<ApiState>>,
    request: Result<Json<VolumeRequest>, JsonRejection>,
) -> Response {
    let Json(request) = match request {
        Ok(value) => value,
        Err(error) => {
            return (
                if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
                    StatusCode::PAYLOAD_TOO_LARGE
                } else {
                    StatusCode::BAD_REQUEST
                },
                Json(serde_json::json!({"error":"Invalid volume request"})),
            )
                .into_response();
        }
    };
    if !(0..=100).contains(&request.volume) {
        return audio_error(tapmypc_core::audio::AudioError::InvalidVolume);
    }
    let Some(handle) = &state.audio else {
        return audio_error(tapmypc_core::audio::AudioError::Unavailable);
    };
    match handle.set_volume(request.volume).await {
        Ok(feedback) => {
            Json(serde_json::json!({"accepted":true,"feedback":feedback})).into_response()
        }
        Err(error) => audio_error(error),
    }
}

fn audio_error(error: tapmypc_core::audio::AudioError) -> Response {
    use tapmypc_core::audio::AudioError;
    let (code, message) = match error {
        AudioError::InvalidDevice => (
            StatusCode::BAD_REQUEST,
            "Choose an available audio output and refresh devices.",
        ),
        AudioError::InvalidVolume => (StatusCode::BAD_REQUEST, "Volume must be 0-100."),
        AudioError::Unavailable => (
            StatusCode::SERVICE_UNAVAILABLE,
            "Audio control is unavailable.",
        ),
        AudioError::Busy => (StatusCode::SERVICE_UNAVAILABLE, "Audio worker is busy."),
        AudioError::TimedOut => (
            StatusCode::GATEWAY_TIMEOUT,
            "Windows audio did not respond in time. A request already running may still finish. Refresh status before sending another change; no automatic retry was sent.",
        ),
    };
    (code, Json(serde_json::json!({"error":message}))).into_response()
}
#[derive(serde::Deserialize)]
struct OutputRequest {
    id: String,
}
async fn audio_outputs(State(state): State<Arc<ApiState>>) -> Response {
    match &state.audio {
        Some(audio) => match audio.outputs().await {
            Ok(outputs) => Json(outputs).into_response(),
            Err(error) => audio_error(error),
        },
        None => Json(Vec::<tapmypc_core::audio::AudioOutput>::new()).into_response(),
    }
}
async fn shortcuts(State(state): State<Arc<ApiState>>) -> Response {
    match state.credential.shortcuts().await {
        Ok(shortcuts) => Json(
            shortcuts
                .into_iter()
                .map(|s| tapmypc_core::preferences::ShortcutSummary {
                    id: s.id,
                    name: s.name,
                    kind: s.kind,
                })
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({"error":"Could not read approved shortcuts."})),
        )
            .into_response(),
    }
}
async fn launch_shortcut(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<uuid::Uuid>,
) -> Response {
    match state.controls.launch_shortcut(&state.credential, id).await {
        Ok(feedback) => {
            Json(serde_json::json!({"accepted":true,"feedback":feedback})).into_response()
        }
        Err(error) => {
            use crate::shortcuts::LaunchError;
            let (status, message) = match error {
                LaunchError::Missing => (
                    StatusCode::BAD_REQUEST,
                    "This shortcut was removed or is not approved.".to_owned(),
                ),
                LaunchError::Storage => (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Could not read approved shortcuts.".to_owned(),
                ),
                LaunchError::Busy => (
                    StatusCode::SERVICE_UNAVAILABLE,
                    "Another shortcut is opening.".to_owned(),
                ),
                LaunchError::Failed(message) => (StatusCode::INTERNAL_SERVER_ERROR, message),
            };
            (status, Json(serde_json::json!({"error":message}))).into_response()
        }
    }
}

async fn select_output(
    State(state): State<Arc<ApiState>>,
    body: Result<Json<OutputRequest>, JsonRejection>,
) -> Response {
    let Json(body) = match body {
        Ok(body) => body,
        Err(error) => return invalid_body(error),
    };
    let Some(audio) = &state.audio else {
        return audio_error(tapmypc_core::audio::AudioError::Unavailable);
    };
    match audio.select_output(body.id).await {
        Ok(feedback) => {
            Json(serde_json::json!({"accepted":true,"feedback":feedback})).into_response()
        }
        Err(error) => audio_error(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{Body, to_bytes},
        http::Request,
    };
    use tapmypc_core::authentication::CredentialHash;
    use tower::ServiceExt;
    // SHA-256 of 64 ASCII zeroes, generated independently with .NET SHA256.
    const HASH: &str = "60e05bd1b195af2f94112fa7197a5c88289058840ce7c6df9693756bc6250f55";
    #[tokio::test]
    async fn status_is_protected_and_unsupported_commands_stay_unavailable() {
        let controls = crate::controls::Controls::new(false, false, Default::default());
        let power = crate::power::PowerWorker::start(controls.clone());
        let diagnostics = crate::diagnostics::Diagnostics::default();
        let app = router(
            Services {
                diagnostics: diagnostics.clone(),
                host: crate::host_info::Info::fixture(),
                live_identity: None,
                viewer_audio: None,
                viewer_backend: crate::viewer_backend::Backend::fixture(None),
                monitors: None,
                bluetooth_radio: None,
                credential: Credentials::Fixture(Arc::new(CredentialHash::from_hex(HASH).unwrap())),
                audio: None,
                controls,
                power: power.handle.clone(),
            },
            "127.0.0.1:12345".into(),
            &"1".repeat(64),
            Default::default(),
        );
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/status")
                    .header("host", "127.0.0.1:12345")
                    .header("x-tapmypc-request-id", "ABCDEF0123456789ABCDEF0123456789")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            response.headers()["x-tapmypc-request-id"],
            "abcdef0123456789abcdef0123456789"
        );
        let report = diagnostics.report();
        assert!(report.contains("request=abcdef0123456789abcdef0123456789"));
        assert!(!report.contains("127.0.0.1") && !report.contains(HASH));
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/status")
                    .header("host", "evil.test")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let bytes = to_bytes(response.into_body(), 4096).await.unwrap();
        assert!(!bytes.is_empty());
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
        assert_eq!(response.status(), StatusCode::OK);
        let status: serde_json::Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
        assert_eq!(status["capabilities"]["audio"], false);
        assert_eq!(status["scheduler"]["pending"], serde_json::Value::Null);
        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/power")
                    .header("host", "127.0.0.1:12345")
                    .header("authorization", format!("Bearer {}", "0".repeat(64)))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        power.shutdown().await;
    }
}

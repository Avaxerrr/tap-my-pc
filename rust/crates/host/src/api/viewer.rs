use super::*;
use axum::extract::ws::{
    Message, WebSocket, WebSocketUpgrade, rejection::WebSocketUpgradeRejection,
};
use futures_util::{SinkExt, StreamExt};
use std::time::Duration;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};
const PROTOCOL: &str = "tapmypc.viewer-status.v1";

pub(super) async fn connect(
    State(state): State<Arc<ApiState>>,
    Extension(client): Extension<AuthenticatedClient>,
    scope: Option<Extension<crate::streaming::Stop>>,
    websocket: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    if matches!(state.endpoint.route, crate::network::Route::Bluetooth) {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    }
    if !state.credential.streaming_permissions(client.0).await.0 {
        return StatusCode::FORBIDDEN.into_response();
    }
    let websocket = match websocket {
        Ok(ws) => ws,
        Err(_) => return StatusCode::BAD_REQUEST.into_response(),
    };
    let Some(Extension(scope)) = scope else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let guard = match crate::streaming::SessionGuard::viewer(&state.credential, client.0).await {
        Ok(guard) => guard,
        Err(error) => return session_error(error),
    };
    let setup = async {
        let port = state.viewer_backend.connection_port().await?;
        let mut backend = TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await?;
        backend.set_nodelay(true)?;
        let mut greeting = [0u8; 12];
        backend.read_exact(&mut greeting).await?;
        if !greeting.starts_with(b"RFB 003.")
            || &greeting[8..10] != b"00"
            || !matches!(greeting[10], b'3' | b'6' | b'7' | b'8')
            || greeting[11] != b'\n'
        {
            return Err(std::io::Error::other("Unexpected VNC greeting"));
        }
        Ok((backend, greeting))
    };
    let result = tokio::select! {
        result = timeout(Duration::from_secs(4), setup) => result,
        _ = crate::streaming::stopped(scope.clone()) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        _ = crate::streaming::stopped(guard.stopped.clone()) => return StatusCode::FORBIDDEN.into_response(),
    };
    let Ok(Ok((backend, greeting))) = result else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({"error":"Start the local UltraVNC Server service on the PC."})),
        )
            .into_response();
    };
    let websocket = websocket
        .protocols([PROTOCOL])
        .max_message_size(64 * 1024)
        .max_frame_size(64 * 1024)
        .write_buffer_size(0)
        .max_write_buffer_size(128 * 1024);
    let reports_ready = websocket.selected_protocol().is_some();
    websocket.on_upgrade(move |socket| {
        bridge(
            socket,
            backend,
            greeting,
            guard,
            scope,
            state,
            reports_ready,
        )
    })
}
pub(super) fn session_error(error: tapmypc_core::streaming::StreamingError) -> Response {
    use tapmypc_core::streaming::StreamingError;
    let status = match error {
        StreamingError::Unauthorized => StatusCode::FORBIDDEN,
        StreamingError::Busy | StreamingError::ViewerRequired => StatusCode::CONFLICT,
        StreamingError::Storage => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (
        status,
        Json(serde_json::json!({"error":"Remote Desktop permission or session is unavailable."})),
    )
        .into_response()
}
async fn bridge(
    socket: WebSocket,
    backend: TcpStream,
    greeting: [u8; 12],
    guard: crate::streaming::SessionGuard,
    scope: crate::streaming::Stop,
    state: Arc<ApiState>,
    reports_ready: bool,
) {
    let (mut sender, mut receiver) = socket.split();
    let (mut input, mut output) = backend.into_split();
    let ready = std::sync::atomic::AtomicBool::new(false);
    let received = async {
        while let Some(Ok(message)) = receiver.next().await {
            match message {
                Message::Binary(bytes) => {
                    if !matches!(
                        timeout(Duration::from_secs(3), output.write_all(&bytes)).await,
                        Ok(Ok(()))
                    ) {
                        break;
                    }
                }
                Message::Text(text) if reports_ready && text.as_str() == "viewer-ready" => {
                    if !ready.load(std::sync::atomic::Ordering::Acquire) && guard.ready().await {
                        ready.store(true, std::sync::atomic::Ordering::Release);
                        state.controls.activity.publish(crate::controls::notice(
                            "Remote Desktop",
                            format!("Remote Desktop connected · {}", guard.name),
                            "Succeeded",
                        ));
                    }
                }
                Message::Ping(_) | Message::Pong(_) => {}
                _ => break,
            }
        }
    };
    let sent = async {
        if !matches!(
            timeout(
                Duration::from_secs(3),
                sender.send(Message::Binary(greeting.to_vec().into()))
            )
            .await,
            Ok(Ok(()))
        ) {
            return;
        }
        let mut buffer = vec![0u8; 32 * 1024];
        loop {
            let count = match input.read(&mut buffer).await {
                Ok(0) | Err(_) => break,
                Ok(count) => count,
            };
            if !matches!(
                timeout(
                    Duration::from_secs(3),
                    sender.send(Message::Binary(buffer[..count].to_vec().into()))
                )
                .await,
                Ok(Ok(()))
            ) {
                break;
            }
        }
    };
    tokio::select! {
        _ = received => {}, _ = sent => {},
        _ = crate::streaming::stopped(scope) => {},
        _ = crate::streaming::stopped(guard.stopped.clone()) => {},
    }
    // Both forwarding futures are dropped before closing. Backpressure never queues frames.
    let _ = timeout(Duration::from_secs(1), sender.send(Message::Close(None))).await;
    if ready.load(std::sync::atomic::Ordering::Acquire) {
        state.controls.activity.publish(crate::controls::notice(
            "Remote Desktop",
            format!("Remote Desktop disconnected · {}", guard.name),
            "Succeeded",
        ));
    }
}

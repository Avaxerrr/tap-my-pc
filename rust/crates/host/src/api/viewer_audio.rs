use super::*;
use axum::extract::ws::{
    CloseFrame, Message, WebSocket, WebSocketUpgrade, close_code,
    rejection::WebSocketUpgradeRejection,
};
use futures_util::{SinkExt, StreamExt};
use std::time::Duration;
use tokio::time::timeout;
const PROTOCOL: &str = "tapmypc.audio.opus.v1";
pub(super) async fn connect(
    State(state): State<Arc<ApiState>>,
    Extension(client): Extension<AuthenticatedClient>,
    scope: Option<Extension<crate::streaming::Stop>>,
    websocket: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    if matches!(state.endpoint.route, crate::network::Route::Bluetooth) {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    }
    let Some(source) = &state.viewer_audio else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let permissions = state.credential.streaming_permissions(client.0).await;
    if !permissions.0 || !permissions.1 {
        return StatusCode::FORBIDDEN.into_response();
    }
    let websocket = match websocket {
        Ok(ws) => ws.protocols([PROTOCOL]),
        Err(_) => return StatusCode::BAD_REQUEST.into_response(),
    };
    if websocket.selected_protocol().is_none() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(Extension(scope)) = scope else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let guard = match crate::streaming::SessionGuard::audio(&state.credential, client.0).await {
        Ok(guard) => guard,
        Err(error) => return super::viewer::session_error(error),
    };
    let capture = tokio::select! {
        result = source.start() => match result { Ok(capture) => capture, Err(_) => return (StatusCode::SERVICE_UNAVAILABLE, Json(serde_json::json!({"error":"Could not capture the default PC playback output."}))).into_response() },
        _ = crate::streaming::stopped(scope.clone()) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        _ = crate::streaming::stopped(guard.stopped.clone()) => return StatusCode::FORBIDDEN.into_response(),
    };
    websocket
        .max_message_size(1024)
        .max_frame_size(1024)
        .write_buffer_size(0)
        .max_write_buffer_size(4096)
        .on_upgrade(move |socket| stream(socket, capture, guard, scope, state))
}
async fn stream(
    socket: WebSocket,
    capture: crate::capture::Capture,
    guard: crate::streaming::SessionGuard,
    scope: crate::streaming::Stop,
    state: Arc<ApiState>,
) {
    state.controls.activity.publish(crate::controls::notice(
        "Remote Desktop audio",
        format!("Sharing PC playback · {}", guard.name),
        "Succeeded",
    ));
    let (mut sender, mut receiver) = socket.split();
    let receive = async {
        while let Some(Ok(message)) = receiver.next().await {
            if !matches!(message, Message::Ping(_) | Message::Pong(_)) {
                break;
            }
        }
    };
    let send = async {
        loop {
            let Some(packet) = capture.next().await? else {
                return Ok::<(), String>(());
            };
            if !matches!(
                timeout(
                    Duration::from_secs(3),
                    sender.send(Message::Binary(packet.into()))
                )
                .await,
                Ok(Ok(()))
            ) {
                return Ok(());
            }
        }
    };
    let failed = tokio::select! { result = send => result.is_err(), _ = receive => false, _ = crate::streaming::stopped(scope) => false, _ = crate::streaming::stopped(guard.stopped.clone()) => false };
    capture.stop();
    if failed {
        state.controls.activity.publish(crate::controls::notice(
            "Remote Desktop audio",
            "Could not capture the default Windows playback output.".into(),
            "Failed",
        ));
    }
    let close = CloseFrame {
        code: if failed {
            close_code::ERROR
        } else {
            close_code::NORMAL
        },
        reason: if failed { "Audio capture failed." } else { "" }.into(),
    };
    let _ = timeout(
        Duration::from_secs(1),
        sender.send(Message::Close(Some(close))),
    )
    .await;
    if capture.shutdown().await.is_err() {
        state.controls.activity.publish(crate::controls::notice(
            "Remote Desktop audio",
            "Playback capture did not stop cleanly.".into(),
            "Failed",
        ));
    }
    state.controls.activity.publish(crate::controls::notice(
        "Remote Desktop audio",
        format!("PC playback sharing ended · {}", guard.name),
        "Succeeded",
    ));
}

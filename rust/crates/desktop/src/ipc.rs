use serde_json::Value;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

// Read the owner snapshot before creating a native window. The existing exchange
// deadline also bounds startup; no default-themed dashboard is shown on failure.
pub fn initial_state(pipe: &str) -> Result<Value, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "Local connection runtime unavailable.")?;
    let reply = runtime.block_on(exchange(pipe, &serde_json::json!({"command":"state"})))?;
    if reply["ok"] != true {
        return Err(
            "Could not load settings from the background host. Open TapMyPC from the tray again."
                .into(),
        );
    }
    let state = &reply["result"];
    if !state["clients"].is_array()
        || (!state["appearance"].is_object() && state["host"]["fixture"] != true)
    {
        return Err(
            "Background host returned incomplete settings. Repair the complete installation."
                .into(),
        );
    }
    Ok(state.clone())
}

pub struct Client {
    send: SyncSender<Value>,
    receive: Receiver<Result<Value, String>>,
}
impl Client {
    pub fn new(pipe: String, context: eframe::egui::Context) -> Self {
        let (send, requests) = sync_channel(4);
        let (replies, receive) = sync_channel(4);
        std::thread::Builder::new()
            .name("tapmypc-dashboard-ipc".into())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build();
                while let Ok(request) = requests.recv() {
                    let result = match &runtime {
                        Ok(runtime) => runtime.block_on(exchange(&pipe, &request)),
                        Err(_) => Err("Local connection runtime unavailable.".into()),
                    };
                    if replies.send(result).is_err() {
                        break;
                    }
                    context.request_repaint();
                }
            })
            .expect("IPC worker creation");
        Self { send, receive }
    }
    pub fn send(&self, request: Value) -> Result<(), String> {
        self.send
            .try_send(request)
            .map_err(|_| "Another dashboard request is pending.".into())
    }
    pub fn receive(&self) -> Option<Result<Value, String>> {
        self.receive.try_recv().ok()
    }
}
#[cfg(windows)]
async fn exchange(pipe: &str, request: &Value) -> Result<Value, String> {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    tokio::time::timeout(std::time::Duration::from_secs(4), async {
        let mut client = tokio::net::windows::named_pipe::ClientOptions::new()
            .open(pipe)
            .map_err(|_| "Background host is unavailable. Open TapMyPC from the tray.")?;
        let mut bytes = serde_json::to_vec(request).map_err(|_| "Invalid local request")?;
        bytes.push(b'\n');
        client
            .write_all(&bytes)
            .await
            .map_err(|_| "Could not send request to host")?;
        let mut line = Vec::new();
        BufReader::new(client.take(131073))
            .read_until(b'\n', &mut line)
            .await
            .map_err(|_| "Could not read host reply")?;
        if line.len() > 131072 {
            return Err("Host reply exceeds limit".into());
        }
        serde_json::from_slice(&line).map_err(|_| "Invalid host reply".into())
    })
    .await
    .map_err(|_| "Background host did not respond in time.".to_owned())?
}
#[cfg(not(windows))]
async fn exchange(_: &str, _: &Value) -> Result<Value, String> {
    Err("Local desktop transport is not implemented for this OS yet.".into())
}

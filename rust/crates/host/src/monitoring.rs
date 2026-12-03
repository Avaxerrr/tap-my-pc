use http_body_util::BodyExt;
use tapmypc_core::monitoring::Snapshot;

/// One fixed loopback collector; no proxies, redirects, or remote destinations.
pub async fn read() -> Option<Snapshot> {
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        let socket = tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, 4587))
            .await
            .ok()?;
        let (mut sender, connection) =
            hyper::client::conn::http1::handshake(hyper_util::rt::TokioIo::new(socket))
                .await
                .ok()?;
        let _connection = Connection(tokio::spawn(async move {
            let _ = connection.await;
        }));
        let request = hyper::Request::builder()
            .uri("/api/metrics")
            .header("host", "127.0.0.1:4587")
            .body(http_body_util::Empty::<axum::body::Bytes>::new())
            .ok()?;
        let response = sender.send_request(request).await.ok()?;
        if !response.status().is_success() {
            return None;
        }
        let mut body = response.into_body();
        let mut bytes = Vec::new();
        while let Some(frame) = body.frame().await {
            let frame = frame.ok()?;
            if let Ok(data) = frame.into_data() {
                if bytes.len() + data.len() > 512 * 1024 {
                    return None;
                }
                bytes.extend_from_slice(&data);
            }
        }
        let snapshot: Snapshot = serde_json::from_slice(&bytes).ok()?;
        snapshot
            .valid(time::OffsetDateTime::now_utc())
            .then_some(snapshot)
    })
    .await
    .ok()
    .flatten()
}
struct Connection(tokio::task::JoinHandle<()>);
impl Drop for Connection {
    fn drop(&mut self) {
        self.0.abort();
    }
}

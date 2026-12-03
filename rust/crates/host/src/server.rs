use hyper_util::{
    rt::{TokioIo, TokioTimer},
    service::TowerToHyperService,
};
use std::{sync::Arc, time::Duration};
use tokio::{net::TcpListener, sync::Semaphore, task::JoinSet, time::timeout};

/// Each listener owns and cancels its active connection tasks on stop/rebind.
pub async fn serve(
    listener: TcpListener,
    app: axum::Router,
    tls: Arc<tokio_rustls::rustls::ServerConfig>,
    power: crate::power::PowerHandle,
    diagnostics: Option<crate::diagnostics::Diagnostics>,
) {
    let acceptor = tokio_rustls::TlsAcceptor::from(tls);
    let slots = Arc::new(Semaphore::new(64));
    let mut tasks = JoinSet::new();
    let (_scope, stream_stop) = crate::streaming::scope();
    loop {
        tokio::select! {
            Some(_)=tasks.join_next(),if !tasks.is_empty()=>{},
            incoming=listener.accept()=>{
                let Ok((socket,peer))=incoming else {break;};
                let Ok(permit)=slots.clone().try_acquire_owned() else {continue;};
                let completion=crate::power::ResponseCompletion::default();
                let service=TowerToHyperService::new(app.clone().layer(axum::Extension(completion.clone())).layer(axum::Extension(peer.ip())).layer(axum::Extension(stream_stop.clone())));
                let acceptor=acceptor.clone(); let power=power.clone(); let diagnostics=diagnostics.clone();
                tasks.spawn(async move {
                    let _permit=permit; let _completion=crate::power::CompletionGuard{completion:completion.clone(),power:power.clone()};
                    let tls = match timeout(Duration::from_secs(if peer.ip().is_loopback() {20} else {10}),acceptor.accept(socket)).await {
                        Ok(Ok(tls)) => tls,
                        result => {
                            if let Some(log) = &diagnostics {
                                log.transport(if result.is_err() { "TLS accept timed out" } else { "TLS accept failed" }, true);
                            }
                            return;
                        }
                    };
                    if !serve_http(tls, service, power, completion, Duration::from_secs(30)).await
                        && let Some(log) = &diagnostics {
                        log.transport("HTTP connection interrupted", true);
                    }
                });
            }
        }
    }
}

/// Both normal and fixture hosts use the same reusable HTTP transport.
pub async fn serve_http<T>(
    tls: T,
    service: TowerToHyperService<axum::Router>,
    power: crate::power::PowerHandle,
    completion: crate::power::ResponseCompletion,
    idle: Duration,
) -> bool
where
    T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let mut builder = hyper::server::conn::http1::Builder::new();
    builder
        .keep_alive(true)
        .max_headers(32)
        .max_buf_size(8192)
        .timer(TokioTimer::new())
        .header_read_timeout(idle);
    let sent = builder
        .serve_connection(
            TokioIo::new(crate::idle_io::IdleIo::new(tls, idle)),
            service,
        )
        .with_upgrades()
        .await
        .is_ok();
    let id = completion
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    if let Some(id) = id {
        power.complete(id, sent);
    }
    sent
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    #[tokio::test]
    async fn multiple_http_requests_reuse_one_stream_until_explicit_close() {
        let worker = crate::power::PowerWorker::start(crate::controls::Controls::new(
            true,
            true,
            Default::default(),
        ));
        let router = axum::Router::new().route("/status", axum::routing::get(|| async { "ok" }));
        let (client, server) = tokio::io::duplex(4096);
        let task = tokio::spawn(serve_http(
            server,
            TowerToHyperService::new(router),
            worker.handle.clone(),
            Default::default(),
            Duration::from_secs(1),
        ));
        let mut client = BufReader::new(client);
        for close in [false, false, true] {
            let header = if close { "Connection: close\r\n" } else { "" };
            client
                .get_mut()
                .write_all(format!("GET /status HTTP/1.1\r\nHost: test\r\n{header}\r\n").as_bytes())
                .await
                .unwrap();
            let mut line = String::new();
            client.read_line(&mut line).await.unwrap();
            assert!(line.contains("200"));
            loop {
                line.clear();
                client.read_line(&mut line).await.unwrap();
                if line == "\r\n" {
                    break;
                }
            }
            let mut body = [0; 2];
            client.read_exact(&mut body).await.unwrap();
            assert_eq!(&body, b"ok");
        }
        tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .unwrap()
            .unwrap();
        worker.shutdown().await;
    }
}

//! Same-user second-launch rendezvous. No command tokens or network endpoints.
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
};
#[derive(serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Endpoint {
    version: u32,
    pid: u32,
    pipe: String,
}
fn read(directory: &Path) -> Result<Endpoint, String> {
    let mut bytes = Vec::new();
    std::fs::File::open(directory.join("runtime-endpoint.json"))
        .map_err(|_| "Host rendezvous unavailable")?
        .take(4097)
        .read_to_end(&mut bytes)
        .map_err(|_| "Host rendezvous unreadable")?;
    if bytes.len() > 4096 {
        return Err("Host rendezvous exceeds bound".into());
    }
    let endpoint: Endpoint =
        serde_json::from_slice(&bytes).map_err(|_| "Host rendezvous invalid")?;
    let suffix = endpoint
        .pipe
        .strip_prefix(r"\\.\pipe\TapMyPC-rust-")
        .ok_or("Invalid host pipe prefix")?;
    if endpoint.version != 1 || endpoint.pid == 0 || uuid::Uuid::parse_str(suffix).is_err() {
        return Err("Invalid host rendezvous".into());
    }
    Ok(endpoint)
}
pub struct Published {
    directory: PathBuf,
    endpoint: Endpoint,
}
impl Published {
    pub fn new(directory: &Path, pipe: &str) -> Result<Self, String> {
        let endpoint = Endpoint {
            version: 1,
            pid: std::process::id(),
            pipe: pipe.into(),
        };
        let mut temporary = tempfile::NamedTempFile::new_in(directory)
            .map_err(|_| "Cannot stage host rendezvous")?;
        temporary
            .write_all(&serde_json::to_vec(&endpoint).map_err(|_| "Cannot encode host rendezvous")?)
            .and_then(|()| temporary.as_file().sync_all())
            .map_err(|_| "Cannot flush host rendezvous")?;
        temporary
            .persist(directory.join("runtime-endpoint.json"))
            .map_err(|_| "Cannot publish host rendezvous")?;
        Ok(Self {
            directory: directory.into(),
            endpoint,
        })
    }
}
impl Drop for Published {
    fn drop(&mut self) {
        if read(&self.directory).is_ok_and(|current| current == self.endpoint) {
            let _ = std::fs::remove_file(self.directory.join("runtime-endpoint.json"));
        }
    }
}
pub async fn open_existing(directory: &Path) -> bool {
    use std::os::windows::io::AsRawHandle;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    let Ok(endpoint) = read(directory) else {
        return false;
    };
    let result = tokio::time::timeout(std::time::Duration::from_secs(2), async {
        let mut client =
            tokio::net::windows::named_pipe::ClientOptions::new().open(&endpoint.pipe)?;
        let mut pid = 0;
        unsafe {
            windows::Win32::System::Pipes::GetNamedPipeServerProcessId(
                windows::Win32::Foundation::HANDLE(client.as_raw_handle()),
                &mut pid,
            )
        }
        .map_err(std::io::Error::other)?;
        if pid != endpoint.pid {
            return Err(std::io::Error::other("Host pipe process mismatch"));
        }
        client
            .write_all(b"{\"command\":\"openDashboard\"}\n")
            .await?;
        let mut line = Vec::new();
        BufReader::new(client.take(4097))
            .read_until(b'\n', &mut line)
            .await?;
        let response: serde_json::Value =
            serde_json::from_slice(&line).map_err(std::io::Error::other)?;
        Ok::<_, std::io::Error>(line.len() <= 4096 && response["ok"] == true)
    })
    .await;
    matches!(result, Ok(Ok(true)))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn second_launch_checks_the_actual_server_pid_before_requesting_a_dashboard() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        for mismatch in [false, true] {
            let root = tempfile::tempdir().unwrap();
            let name = format!(r"\\.\pipe\TapMyPC-rust-{}", uuid::Uuid::new_v4());
            let mut server = crate::platform::local_security::pipe(&name, true).unwrap();
            let _published = Published::new(root.path(), &name).unwrap();
            if mismatch {
                let mut value = read(root.path()).unwrap();
                value.pid += 1;
                std::fs::write(
                    root.path().join("runtime-endpoint.json"),
                    serde_json::to_vec(&value).unwrap(),
                )
                .unwrap();
            }
            let peer = tokio::spawn(async move {
                server.connect().await.unwrap();
                let mut request = vec![0; 128];
                let count = server.read(&mut request).await.unwrap();
                if mismatch {
                    assert_eq!(count, 0);
                } else {
                    assert_eq!(&request[..count], b"{\"command\":\"openDashboard\"}\n");
                    server.write_all(b"{\"ok\":true}\n").await.unwrap();
                }
            });
            assert_eq!(open_existing(root.path()).await, !mismatch);
            peer.await.unwrap();
        }
    }
    #[test]
    fn rendezvous_is_bounded_and_only_its_current_publisher_removes_it() {
        let root = tempfile::tempdir().unwrap();
        let pipe = format!(r"\\.\pipe\TapMyPC-rust-{}", uuid::Uuid::new_v4());
        let published = Published::new(root.path(), &pipe).unwrap();
        assert_eq!(read(root.path()).unwrap().pipe, pipe);
        drop(published);
        assert!(!root.path().join("runtime-endpoint.json").exists());
        let published = Published::new(root.path(), &pipe).unwrap();
        std::fs::write(
            root.path().join("runtime-endpoint.json"),
            br#"{"version":1,"pid":1,"pipe":"unrelated"}"#,
        )
        .unwrap();
        drop(published);
        assert!(root.path().join("runtime-endpoint.json").exists());
        assert!(read(root.path()).is_err());
        std::fs::write(root.path().join("runtime-endpoint.json"), vec![0; 4097]).unwrap();
        assert!(read(root.path()).is_err());
    }
}

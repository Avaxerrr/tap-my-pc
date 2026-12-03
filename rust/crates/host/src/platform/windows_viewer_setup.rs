//! Reuses the existing verified UltraVNC setup script; secrets travel only over a PID-checked local pipe.
use crate::remote_desktop::{Outcome, Progress, Request};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{io::Write, os::windows::io::AsRawHandle, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::windows::named_pipe::NamedPipeServer,
};
use zeroize::Zeroizing;

const SCRIPT: &str = include_str!("../../../../../assets/windows/SetupCaptureService.ps1");
pub type Report = Arc<dyn Fn(Progress) + Send + Sync>;

fn command(request: &Request, pipe: &str, parent: u32) -> Result<String, String> {
    if !pipe
        .strip_prefix("TapMyPC.RemoteDesktop.")
        .is_some_and(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err("Invalid internal setup pipe".into());
    }
    let mut compressor = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    compressor
        .write_all(SCRIPT.as_bytes())
        .map_err(|_| "Cannot compress setup component")?;
    let packed = STANDARD.encode(
        compressor
            .finish()
            .map_err(|_| "Cannot finish setup component")?,
    );
    let wrapper = format!(
        "$bytes=[Convert]::FromBase64String('{packed}'); $stream=[IO.Compression.GZipStream]::new([IO.MemoryStream]::new($bytes),[IO.Compression.CompressionMode]::Decompress); $reader=[IO.StreamReader]::new($stream); try{{$script=$reader.ReadToEnd()}}finally{{$reader.Dispose()}}; & ([scriptblock]::Create($script)) -Operation {} -MaxFps {} -KeepWallpaper ${} -PipeName '{pipe}' -ParentProcessId {parent}; exit $LASTEXITCODE",
        request.operation.name(),
        request.max_fps,
        request.keep_wallpaper,
    );
    Ok(STANDARD.encode(
        wrapper
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>(),
    ))
}
pub async fn run(mut request: Request, report: Report) -> Result<Outcome, String> {
    request.validate()?;
    let password = request.password.take().map(Zeroizing::new);
    // Open as the owner before elevation. The helper never receives this path.
    let installer = if let Some(path) = request.installer_path.take() {
        let file = tokio::fs::File::open(path)
            .await
            .map_err(|_| "Cannot open selected installer")?;
        let info = file
            .metadata()
            .await
            .map_err(|_| "Cannot inspect selected installer")?;
        if !info.is_file() || !(1..=64 * 1024 * 1024).contains(&info.len()) {
            return Err("Choose a complete UltraVNC installer no larger than 64 MB".into());
        }
        Some(file)
    } else {
        None
    };
    let name = format!("TapMyPC.RemoteDesktop.{}", uuid::Uuid::new_v4().simple());
    let mut pipe = super::local_security::setup_pipe(&format!(r"\\.\pipe\{name}"))
        .map_err(|_| "Cannot secure setup progress pipe")?;
    let encoded = command(&request, &name, std::process::id())?;
    report(Progress {
        message: "Waiting for Windows administrator approval…".into(),
        percent: None,
    });
    let process =
        tokio::task::spawn_blocking(move || super::windows_elevation::Process::launch(&encoded))
            .await
            .map_err(|_| "Windows setup launcher failed")??;
    let Some(process) = process else {
        return Ok(Outcome::canceled());
    };
    let connected = tokio::select! {
        result = tokio::time::timeout(Duration::from_secs(25), pipe.connect()) => matches!(result, Ok(Ok(()))),
        _ = process.wait() => false,
    };
    let result = if connected {
        tokio::time::timeout(
            Duration::from_secs(30 * 60),
            exchange(
                &mut pipe,
                process.id(),
                password.as_deref().map(|p| p.as_str()),
                installer,
                report.clone(),
            ),
        )
        .await
        .map_err(|_| "Windows setup reporting timed out".to_owned())
        .and_then(|r| r)
    } else {
        Err("Windows setup closed or could not connect to its secured progress pipe".into())
    };
    drop(pipe);
    if process.exit_code()?.is_none() {
        report(Progress {
            message: "Waiting for the Windows setup process to finish…".into(),
            percent: None,
        });
    }
    // Do not kill an installer or claim it finished merely because reporting failed.
    // The coordinator continues blocking normal app exit until this owned helper exits.
    let exit = process.wait().await?;
    let mut outcome = result?;
    if exit != 0 {
        outcome.generated_password = None;
        outcome.result = "Failed";
        if outcome.error.is_none() {
            outcome.error = Some("Windows Remote Desktop setup did not finish".into());
        }
    } else if outcome.error.is_some() {
        outcome.generated_password = None;
        outcome.result = "Failed";
    }
    outcome.remember_chosen_password(
        request.remember_generated_password,
        password.as_ref().map(|p| p.as_str()),
    );
    Ok(outcome)
}
async fn exchange(
    pipe: &mut NamedPipeServer,
    expected_pid: u32,
    password: Option<&str>,
    mut installer: Option<tokio::fs::File>,
    report: Report,
) -> Result<Outcome, String> {
    let mut pid = 0;
    unsafe {
        windows::Win32::System::Pipes::GetNamedPipeClientProcessId(
            windows::Win32::Foundation::HANDLE(pipe.as_raw_handle()),
            &mut pid,
        )
    }
    .map_err(|_| "Cannot identify setup process")?;
    if pid == 0 || pid != expected_pid {
        return Err("Windows setup process identity mismatch".into());
    }
    let (input, mut output) = tokio::io::split(pipe);
    output
        .write_all(password.unwrap_or("").as_bytes())
        .await
        .map_err(|_| "Setup password delivery failed")?;
    output
        .write_all(if installer.is_some() {
            b"\nlocal\n"
        } else {
            b"\ndownload\n"
        })
        .await
        .map_err(|_| "Setup source delivery failed")?;
    let mut reader = BufReader::new(input);
    let mut outcome = Outcome::completed();
    let mut sent_installer = false;
    for _ in 0..10000 {
        let mut line = Vec::new();
        let count = (&mut reader)
            .take(8193)
            .read_until(b'\n', &mut line)
            .await
            .map_err(|_| "Setup progress pipe failed")?;
        if count == 0 {
            return Ok(outcome);
        }
        if count > 8192 || line.last() != Some(&b'\n') {
            return Err("Setup progress exceeded its bound".into());
        }
        let event: serde_json::Value =
            serde_json::from_slice(&line).map_err(|_| "Invalid setup progress message")?;
        if let Some(message) = event["progress"].as_str() {
            if message.len() > 2048 {
                return Err("Setup progress text exceeded its bound".into());
            }
            report(Progress {
                message: message.into(),
                percent: event["percent"]
                    .as_u64()
                    .filter(|p| *p <= 100)
                    .map(|p| p as u8),
            });
        }
        if event["installerRequested"] == true {
            if sent_installer {
                return Err("Repeated installer request".into());
            }
            let source = installer
                .as_mut()
                .ok_or("Setup requested an unselected installer")?;
            sent_installer = true;
            let mut buffer = vec![0; 48 * 1024];
            let mut total = 0usize;
            loop {
                let count = source
                    .read(&mut buffer)
                    .await
                    .map_err(|_| "Selected installer became unreadable")?;
                if count == 0 {
                    break;
                }
                total += count;
                if total > 64 * 1024 * 1024 {
                    return Err("Selected installer exceeds 64 MB".into());
                }
                let encoded = STANDARD.encode(&buffer[..count]);
                output
                    .write_all(encoded.as_bytes())
                    .await
                    .map_err(|_| "Installer transfer failed")?;
                output
                    .write_all(b"\n")
                    .await
                    .map_err(|_| "Installer transfer failed")?;
            }
            if total == 0 {
                return Err("Selected installer became empty".into());
            }
            output
                .write_all(b"\n")
                .await
                .map_err(|_| "Installer transfer failed")?;
        }
        if let Some(error) = event["error"].as_str() {
            if error.len() > 2048 {
                return Err("Setup failure text exceeded its bound".into());
            }
            outcome.error = Some(error.into());
            outcome.download_failed = event["downloadFailed"] == true;
        }
        if let Some(secret) = event["password"].as_str() {
            if !crate::remote_desktop::valid_password(secret) {
                return Err("Invalid generated viewer password".into());
            }
            outcome.generated_password = Some(Zeroizing::new(secret.into()));
        }
    }
    Err("Setup progress count exceeded its bound".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote_desktop::Operation;
    #[test]
    fn embedded_command_roundtrips_script_and_never_contains_owner_secrets_or_paths() {
        let request = Request {
            operation: Operation::Configure,
            max_fps: 25,
            keep_wallpaper: true,
            password: Some("Secret12".into()),
            remember_generated_password: false,
            installer_path: Some(r"C:\private\installer.exe".into()),
        };
        let encoded = command(
            &request,
            "TapMyPC.RemoteDesktop.0123456789abcdef0123456789abcdef",
            123,
        )
        .unwrap();
        assert!(encoded.len() < 30000);
        let bytes = STANDARD.decode(encoded).unwrap();
        let wrapper = String::from_utf16(
            &bytes
                .chunks_exact(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .collect::<Vec<_>>(),
        )
        .unwrap();
        assert!(!wrapper.contains("Secret12") && !wrapper.contains("private"));
        let packed = wrapper
            .split("FromBase64String('")
            .nth(1)
            .unwrap()
            .split("')")
            .next()
            .unwrap();
        let compressed = STANDARD.decode(packed).unwrap();
        let mut original = String::new();
        std::io::Read::read_to_string(
            &mut flate2::read::GzDecoder::new(&compressed[..]),
            &mut original,
        )
        .unwrap();
        assert_eq!(original, SCRIPT);
    }
    #[tokio::test]
    async fn helper_pid_is_checked_before_secrets_and_installer_bytes_are_bounded() {
        for mismatch in [true, false] {
            let name = format!(r"\\.\pipe\TapMyPC-setup-fixture-{}", uuid::Uuid::new_v4());
            let mut server = super::super::local_security::setup_pipe(&name).unwrap();
            let client = tokio::net::windows::named_pipe::ClientOptions::new()
                .open(&name)
                .unwrap();
            server.connect().await.unwrap();
            let fixture = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(fixture.path(), [42; 100000]).unwrap();
            let file = tokio::fs::File::open(fixture.path()).await.unwrap();
            let peer = tokio::spawn(async move {
                let mut reader = BufReader::new(client);
                let mut line = String::new();
                reader.read_line(&mut line).await.unwrap();
                if mismatch {
                    assert!(line.is_empty());
                    return;
                }
                assert_eq!(line, "Pass1234\n");
                line.clear();
                reader.read_line(&mut line).await.unwrap();
                assert_eq!(line, "local\n");
                reader
                    .get_mut()
                    .write_all(b"{\"installerRequested\":true}\n")
                    .await
                    .unwrap();
                let mut bytes = Vec::new();
                loop {
                    line.clear();
                    reader.read_line(&mut line).await.unwrap();
                    if line == "\n" {
                        break;
                    }
                    bytes.extend(STANDARD.decode(line.trim()).unwrap());
                }
                assert_eq!(bytes, vec![42; 100000]);
                reader.get_mut().write_all(b"{\"progress\":\"Verified fixture transfer\",\"percent\":100}\n{\"password\":\"New12345\"}\n").await.unwrap();
            });
            let result = exchange(
                &mut server,
                if mismatch {
                    std::process::id() + 1
                } else {
                    std::process::id()
                },
                Some("Pass1234"),
                Some(file),
                Arc::new(|_| {}),
            )
            .await;
            drop(server);
            peer.await.unwrap();
            if mismatch {
                assert!(result.is_err());
            } else {
                assert_eq!(
                    result.unwrap().generated_password.unwrap().as_str(),
                    "New12345"
                );
            }
        }
    }
}

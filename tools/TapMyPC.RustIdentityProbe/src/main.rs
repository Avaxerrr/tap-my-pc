//! Identity access probe; optional bounded loopback-only handshake fixture.
#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use schannel::{
        cert_context::HashAlgorithm,
        cert_store::CertStoreBuilder,
        schannel_cred::{Builder, Direction},
    };
    use serde::Deserialize;
    #[derive(Deserialize)]
    struct Identity {
        #[serde(rename = "CertificateThumbprint")]
        thumbprint: String,
    }
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let serve = args.first().is_some_and(|arg| arg == "--serve-once");
    if args.len() != if serve { 3 } else { 1 } {
        return Err("Pass identity.json, or --serve-once identity.json readiness-file".into());
    }
    let path = &args[usize::from(serve)];
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(131073)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 131072 {
        return Err("Identity file exceeds limit".into());
    }
    let identity: Identity = serde_json::from_slice(&bytes)?;
    if identity.thumbprint.len() != 40
        || !identity.thumbprint.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err("Invalid certificate reference".into());
    }
    let store = CertStoreBuilder::new()
        .read_only()
        .open_current_user("My")?;
    let mut selected = None;
    for cert in store.certs() {
        // SHA-1 is only the legacy Windows store locator, not a trust decision.
        let hex: String = cert
            .fingerprint(HashAlgorithm::sha1())?
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect();
        if hex.eq_ignore_ascii_case(&identity.thumbprint) {
            selected = Some(cert);
            break;
        }
    }
    let cert = selected.ok_or("Referenced certificate missing")?;
    if !cert.is_time_valid()? {
        return Err("Certificate not currently valid".into());
    }
    let _key = cert
        .private_key()
        .silent(true)
        .compare_key(true)
        .acquire()?;
    let credentials = Builder::new().cert(cert).acquire(Direction::Inbound)?;
    if serve {
        use std::{
            io::Write,
            net::TcpListener,
            time::{Duration, Instant},
        };
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        // create_new prevents silently replacing an existing fixture file.
        let mut ready = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&args[2])?;
        writeln!(ready, "{}", listener.local_addr()?.port())?;
        drop(ready);
        let deadline = Instant::now() + Duration::from_secs(15);
        let socket = loop {
            match listener.accept() {
                Ok((socket, _)) => break socket,
                Err(error)
                    if error.kind() == std::io::ErrorKind::WouldBlock
                        && Instant::now() < deadline =>
                {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(error) => return Err(error.into()),
            }
        };
        // Windows accepted sockets can inherit the listener's nonblocking mode.
        socket.set_nonblocking(false)?;
        socket.set_read_timeout(Some(Duration::from_secs(5)))?;
        socket.set_write_timeout(Some(Duration::from_secs(5)))?;
        let mut tls = schannel::tls_stream::Builder::new()
            .accept(credentials, socket)
            .map_err(|error| format!("TLS handshake failed: {error}"))?;
        let mut message = [0u8; 4];
        tls.read_exact(&mut message)?;
        if &message != b"PING" {
            return Err("Unexpected fixture message".into());
        }
        tls.write_all(b"PONG")?;
        tls.flush()?;
        println!("Loopback TLS exchange completed.");
        return Ok(());
    }
    println!(
        "Certificate found; private key acquired silently; inbound TLS credentials acquired. No key exported or listener opened."
    );
    Ok(())
}

#[cfg(not(windows))]
fn main() {
    eprintln!("This probe requires Windows CurrentUser certificate storage.");
    std::process::exit(1);
}

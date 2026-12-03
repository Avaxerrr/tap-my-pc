# Windows identity feasibility probe

Development tool, not a replacement host. Requires the same Windows user that
owns the referenced identity. Run from the repository root:

```powershell
cargo run --release --locked --manifest-path tools/TapMyPC.RustIdentityProbe/Cargo.toml -- "$env:LOCALAPPDATA\TapMyPC\identity.json"
```

Default mode opens CurrentUser/My read-only; selects only the saved certificate thumbprint;
checks validity; silently acquires the matching key handle; acquires inbound
Schannel credentials. It never exports a key, opens a listener, renews a
certificate, writes settings, or prints identifiers/credentials. Failure does
not fall back to another certificate or create an identity.

Optional `--serve-once identity.json readiness-file` mode accepts one bounded
loopback TLS connection and exchanges four-byte PING/PONG messages. The readiness
file must not already exist. Use only with the disposable fixture below, not
production identities. No application credentials or PC commands are involved.

The companion `tools/TapMyPC.RustTlsCheck` harness creates a unique non-exportable
RSA CNG key and certificates in CurrentUser/My, runs original/renewed-leaf TLS
exchanges with an SPKI-pinning .NET client, rejects a wrong pin, and checks that
the Rust preflight refuses an expired certificate. It removes only its own
certificates/key/files in a finally block. It neither installs a trusted root nor
reads production settings. Example after building this probe:

```powershell
dotnet run --project tools/TapMyPC.RustTlsCheck --configuration Release -- tools/TapMyPC.RustIdentityProbe/target/release/tapmypc-identity-probe.exe
```

The optional companion harness requires the .NET SDK pinned by `global.json`.
The Rust probe is built with Cargo and is separate from the production host.

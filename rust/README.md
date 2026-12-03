# Rust Windows application

The Windows app has a native tray/background host and an on-demand egui settings
process. The API remains shared with Android and the browser. Current platform
support and unresolved acceptance items are in [known limitations](../docs/known-limitations.md).

## Build and verify

Windows development needs Rust 1.95.0, MSVC/C++ build tools, CMake and PowerShell 7.
Use the repository root:

```powershell
cargo fmt --all --check --manifest-path rust/Cargo.toml
rustfmt --check rust/windows_resources.rs
cargo test --workspace --locked --manifest-path rust/Cargo.toml
cargo clippy --workspace --locked --manifest-path rust/Cargo.toml --all-targets -- -D warnings
cargo build --workspace --release --locked --manifest-path rust/Cargo.toml
```

The normal Rust build/tests do not require .NET or the retained C# `src/` tree.
Runtime resources come from [`assets/`](../assets/README.md), including fonts,
icons, browser files and the Windows capture setup helper. The firewall comparison
uses a frozen script fixture under `crates/host/tests/fixtures`.

`Directory.Build.props` is shared Windows release metadata, read as XML by the
Rust build scripts; it is not a .NET build dependency. Cargo workspace version
must match it. Android's version is independently owned by `mobile/pubspec.yaml`.

## Packages

```powershell
pwsh -NoProfile -File tools/Stage-RustRelease.ps1
pwsh -NoProfile -File tools/Test-RustPackageUpdate.ps1 -PackageDirectory <package-folder>
```

Stage-RustRelease builds Windows x64 with static CRT, embeds versions/icon/DPI
manifest, includes dependency notices and records file hashes. It requires a fresh
package directory and neither installs nor launches the result. It respects
`CARGO_TARGET_DIR`. Keep the full output together and launch `TapMyPC.exe`;
`tapmypc-desktop.exe` is the on-demand settings renderer. No .NET or separate
Visual C++ runtime is required on the target PC.

See [setup and updates](../docs/setup.md#apply-a-staged-update) before replacing a
running app. The updater waits for a normal tray exit and preserves a complete
binary backup and separate per-user settings.

## Code boundaries

- `crates/core`: portable feature rules, validation, authorization and protocol models.
- `crates/host`: authoritative feature services, HTTPS, owner IPC and Windows adapters.
- `crates/desktop`: egui presentation and bounded owner-command requests.
- `windows_resources.rs`: native release metadata and resource compilation.
- `../assets`: canonical current runtime assets.

The host owns power execution even when a listener restarts. Closing settings does
not close the host. API endpoints and UI widgets delegate Windows operations to
feature services/adapters. Native setup still uses built-in Windows PowerShell (including small inline C#
Win32 declarations) and the UltraVNC backend. It does not load the retained C#
project assemblies; these transient Windows integrations remain separate. See the
[architecture](../docs/architecture.md) and [security guide](../docs/security.md).

## Isolated development tools

The normal executable uses protected owner state. Fixture and verification modes
are separate, explicitly isolated entry points and must not be pointed at live
settings. `tools/Preview-RustDesktop.ps1` opens a disposable UI preview, with
native controls disabled. `tools/Render-RustUiParity.ps1` captures isolated
presentation fixtures. Fixture addresses and disabled controls do not describe a
normal production launch.

Optional .NET tools in `tools/TapMyPC.RustTlsCheck` and related comparison projects
exercise pinned TLS, authentication, control responses, identity lifecycle and
viewer/audio ownership. Build those with the SDK in `global.json`. They are
comparison tooling, not runtime or normal Rust build dependencies. Run disruptive
hardware checks only deliberately on a suitable PC; fixtures must not be mistaken
for physical power/capture acceptance.

## Existing installations and reference code

The Rust host uses separate protected state under `%LOCALAPPDATA%/TapMyPC-Rust`.
Supported C# settings can be imported while preserving identity and client hashes.
Invalid or missing authority is reported rather than silently replaced. Keep a
verified binary backup and current authority for deliberate rollback; do not
restore stale credentials that could revive revoked clients.

The exact earlier source is preserved by `csharp-v0.19.16-build56`, with the
original C# tree/assets left intact. See [the C# reference guide](../docs/csharp-reference.md)
for checkout, comparison and rollback instructions. This reference does not
imply that every edge case is equivalent between implementations.

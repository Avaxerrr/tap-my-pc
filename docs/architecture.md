# Architecture

TapMyPC separates portable feature rules, platform operations, API transport and
presentation. The Windows desktop app is Rust; Android is Flutter and the browser
remote is served by the host. The [C# implementation](csharp-reference.md) is kept
as a frozen behavior reference.

## Repository layout

| Path | Responsibility |
| --- | --- |
| `rust/crates/core` | Portable validation, authorization, preferences, timers, presence and protocol models |
| `rust/crates/host` | Authoritative background host, HTTPS API, owner IPC and Windows adapters |
| `rust/crates/desktop` | On-demand native settings UI, layout, theme, fonts and owner-command presentation |
| `assets` | Current application fonts, icons, browser files and Windows setup helper |
| `mobile` | Android client, per-PC sessions, UI, wake dispatch and native byte/audio bridges |
| `src`, `tests` | Preserved C# implementation and its tests; not production Rust dependencies |
| `tools` | Packaging/update helpers and optional isolated comparison tools |

```mermaid
flowchart LR
  Phone[Flutter Android] --> API[Host HTTPS API]
  Browser[Browser remote] --> API
  Settings[On-demand settings] --> IPC[Owner-only named pipe]
  API --> Features[Host feature services]
  IPC --> Features
  Features --> Rules[Portable core rules]
  Features --> Windows[Windows adapters]
```

LAN and Tailscale carry pinned HTTPS. Android Bluetooth RFCOMM carries opaque TLS
bytes to a process-owned loopback listener; it does not define a separate command
API. Discovery provides hints, never authority. Every candidate must verify the
saved PC identity before credentials are transmitted.

## Host and presentation ownership

The host owns pairing, settings, connection preferences, timers, native workers
and capture integration. API endpoints validate requests and call feature
services; widgets and endpoints do not implement Windows operations directly.
The settings process uses bounded, owner-only named-pipe messages. It can close
or crash without stopping the host. A Windows job owns the renderer's lifetime
when the host exits.

Settings reads an owner snapshot before creating its window. Saved appearance
and bundled fonts are installed before the first frame. A failed initial read
opens an error surface rather than a dashboard with uninitialized preferences.
The host only loads notification/countdown rendering resources while needed.

Current assets are embedded from `assets/`; release packaging copies notices from
there. The C# tree keeps its original asset copies for standalone reference
builds. A frozen firewall-script test fixture preserves the reference predicate
without compiling or reading C# source during Rust tests.

## Authentication and persistence

The host keeps a non-exportable Windows identity key and serves a certificate
bound to that key. Android enrolls against a locally supplied fingerprint, then
learns the stable key pin from the verified TLS peer. Same-key renewal preserves
pairing; explicit identity replacement revokes access and requires re-pairing.
Manual/QR invitations are single-use and bounded. Native credentials are returned
only during enrollment and stored as hashes on the PC. Browser sessions use
HttpOnly cookies with same-origin mutation checks.

Protected, atomically persisted host state is authoritative. Android keeps
separate protected profiles for each PC. Invalid security state is preserved and
reported; it is not silently reset to open enrollment. The current Rust state
location is separate from retained C# state. Existing-installation import and
rollback must preserve current authority and revoked credentials; see
[setup](setup.md) and [the reference guide](csharp-reference.md).

## Transport lifecycle

The host binds eligible local addresses automatically, with opt-in Tailscale and
session-scoped approval for Public networks. Localhost is a debugging override.
Listeners reconcile configuration, adapter and identity changes. Each listener
owns its connections and stops them when its authority changes.

HTTP/1.1 TLS connections support reuse. Ordinary connections, headers and bodies
have bounded resource/wait limits. Immediate power responses request connection
closure so dispatch follows response completion. Bluetooth teardown stops
accepting, cancels/drains forwarding children, then stops its loopback server.
An unknown/failed radio query retains an existing listener; explicit disable or
confirmed Off still stops it. Native status reads have a two-second asynchronous
budget. See [the API contract](api.md) for transport details.

Verbose diagnostics distinguish tracked request arrival, prepared HTTP responses,
TLS acceptance and forwarding stages. The event ring is bounded and excludes
credentials and free-form server error text. A prepared response does not prove
that the client received it.

## Commands and timers

Commands are single-flight where required and are never automatically replayed.
The PC owns power timers. An immediate action is reserved until the HTTP response
completes, then synchronously handed to the host power worker. Listener restart
cannot cancel native execution or its scheduler cleanup. An unsent response
abandons its reservation. Native operations retain their permits until actual
completion, including when a caller stops waiting.

Native audio and monitor work uses bounded queues/permits and reply deadlines.
A timeout can leave already-running native work in progress; clients refresh
before deciding on another action. Applications are not force-closed by default.
Command feedback remains visible in the client and in silent, non-modal PC
notifications that do not steal focus.

## Mobile sessions and readings

A bounded foreground pool owns up to four per-PC clients, last-known status,
device lists and Stats caches. Selection changes the displayed PC without
unconditionally discarding a healthy network session. Unselected sessions expire
after 30 seconds without use; recent verification can be reused while refreshing.
Credential, mode or explicit address changes invalidate the corresponding session.
App pause closes the pool. Late results cannot restore a disposed session or
replace another PC's visible data.

Unselected Bluetooth streams are released. Foreground network availability
checks can prefetch a small Stats snapshot; viewer/audio streams stay on demand.
Cache freshness is separate from connectivity. Optional device-list failures do
not by themselves turn a successful status read into an offline PC.

Each HTTP exchange owns one deadline across queued opening, request preparation,
headers and body consumption. Expiry aborts opened work, cancels an incomplete
body and rejects a late queued open before dispatch. A consumed HTTP error keeps
its healthy connection. Rate limiting uses Retry-After and does not trigger route
recovery. Authentication rejection requires re-pairing. Post-command read refreshes
are coalesced and only affected device categories reload.

## Capture, monitoring and wake

Remote Desktop uses a verified local UltraVNC service/worker behind the pinned
WebSocket endpoint. Service/PID/path/listener checks precede use; arbitrary
processes and externally bound capture listeners are rejected. Viewer/audio
permissions are separate and revocable. The Windows PowerShell helper in
`assets/windows` manages capture setup. It uses built-in Windows PowerShell and
small inline C# Win32 declarations, independently of the retained C# projects.
This helper is transient rather than part of the resident host.

Hardware monitoring reads the selected PC's local collector. Wake routing is
independent of the post-wake control connection: direct LAN wake, a configured
wake device, or a supported relay sends an explicit request and readiness is
confirmed separately through authenticated status. The current PC remains
visible in power confirmations and no command is redirected to another PC.

## Platform boundary and limits

Windows-specific code includes native operations, CNG identity/storage, local
security, tray/notifications, service setup and firewall integration. The core
and GUI toolkit are reusable foundations; Rust does not supply completed ports.
See [known limitations](known-limitations.md), [security](security.md), and
[mobile connections](mobile-connections.md).

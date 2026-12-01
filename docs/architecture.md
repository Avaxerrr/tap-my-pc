# Architecture

## Overview

One Windows process hosts the WPF application, tray integration, local-network API, prototype web assets, and background feature services. The projects below define code boundaries, not separate executables or Windows services.

```text
Browser remote / Flutter Android client
                    |
   HTTPS over LAN / Tailscale / Bluetooth RFCOMM
                    |
             Core feature handlers
                    |
         Windows-specific implementations

```

Android verifies the saved PC identity on every route. Bluetooth carries the authenticated HTTPS API through a process-owned loopback listener. WPF view models call the same core handlers.

The PC listener remains independent of any client screen. The web prototype is a replaceable client; its HTML/CSS/JavaScript will not automatically convert to Flutter widgets.

## Solution layout

```text
TapMyPC.sln
src/
  TapMyPC.Desktop/       # WPF dashboard, tray, and connection lifecycle
  TapMyPC.Core/          # Feature commands, pairing, timers, and platform interfaces
  TapMyPC.Windows/       # Windows implementations, settings, and native interop
  TapMyPC.Api/           # HTTPS host, endpoints, contracts, and browser assets
tests/TapMyPC.Tests/
mobile/                  # Flutter Android app, native Android bridges, and tests
tools/                   # Simulator, verification harnesses, and updater
```

## Responsibilities and dependencies

| Project | Responsibility | References |
| --- | --- | --- |
| Core | Feature behavior, commands/results, interfaces for platform operations, timer and preset coordination | No WPF, HTTP, or Windows-specific dependencies |
| Windows | Implement platform interfaces using Windows APIs; isolate native interop | Core |
| Api | ASP.NET Core endpoints, request/response contracts, remote authentication, prototype assets | Core |
| Desktop | WPF views/view models, tray lifecycle, settings UI, startup composition and dependency injection | Core, Windows, Api |
| Tests | Focused behavior and integration verification | Projects under test |

Desktop wires implementations and hosts the API through application startup/shutdown. ConnectionListenerHost owns the LAN, Tailscale, and Bluetooth listener lifecycles, certificate use, and discovery. SettingsViewModel serializes host operations with settings changes and publishes their results to WPF. API endpoints validate requests and call core handlers. WPF uses the same handlers through view models. Neither layer directly invokes platform APIs.

## Organization rules

- Group behavior by feature rather than accumulating unrelated methods in generic Utils or Manager classes.
- Use constructor injection and explicit ownership. Avoid global mutable state and service locator patterns.
- Keep native calls and their error handling in Windows implementations.
- Use asynchronous listeners and cancellation for background work; do not continuously poll for commands.
- Keep the tray usable when settings are closed. Closing a settings window should not accidentally terminate the listener.
- Dispose listeners and background work during application exit.
- Do not add a separate Windows service unless a concrete requirement justifies it. Interactive-session controls need particular care if that changes.

Bluetooth radio control uses a separate Core interface and asynchronous command handler. Windows implements it with WinRT radio APIs, filters exclusively for Bluetooth adapters, and requests change permission on the WPF Dispatcher only when needed. The status endpoint reads radio state without requesting permission. Radio changes are available over the local network and Tailscale. Bluetooth command transport uses WindowsRfcommServer and Desktop/Connections/BluetoothConnectionHost. It forwards encrypted bytes to a fixed loopback ApiHost and shares the same feature handlers, pairing, timers, and activity.

Audio output and per-monitor controls have dedicated Core interfaces with Windows implementations. HardwareCommands validates selections/ranges and publishes shared activity. The API serves device lists separately from the two-second status poll; the phone refreshes them on connection, after commands, on request, or on the ten-second foreground retry cadence when a list previously failed. Monitor I/O runs off the UI thread, serializes changes, briefly caches reads, and always releases native physical-monitor handles. Built-in brightness uses WMI where available; external displays use DDC/CI.

ShortcutCatalog owns the locally approved list. Only the PC settings UI can add/remove entries, persisted through LocalSettings. Remote clients receive names, kinds, and opaque IDs, then request launch by ID. The Windows launcher resolves the approved target and uses Windows shell launching without remotely supplied command lines or arguments. App paths and website URLs are not exposed in remote list responses.

## API and Flutter transition

- Start with a documented, versioned API under `/api/v1`.
- Use transport DTOs that do not expose WPF or Windows implementation types.
- Define consistent success/error responses, supported capabilities, and units such as volume and timer duration before implementing endpoints.
- Prefer explicit desired-state operations where possible. Prevent automatic retries from duplicating non-idempotent power or timer actions.
- Separate command acceptance from confirmed device state, especially for power transitions that end the connection.
- The Windows host owns timers, paired-client records, preferences, and authoritative state.
- Flutter implements its own UI and API client while reusing the server behavior and protocol. A documented command contract, not a shared programming language, provides compatibility.
- Bluetooth is a byte transport adapter for the existing HTTPS API. Keep feature handlers independent of transport; do not duplicate commands or add a speculative transport framework.

Implemented routes and DTOs are documented in [API contract](api.md). The web remote polls status every two seconds while visible. It uses a Secure, HttpOnly, SameSite=Strict cookie; existing localStorage credentials migrate through an authenticated same-origin endpoint. Native clients retain pinned bearer authentication. The PC persists only credential hashes and client metadata. Pairing uses a locally generated, single-use six-digit code that expires after five minutes or five incorrect attempts. Remote clients cannot generate pairing codes.

## Local-network access

Pairing and authenticated commands are required. Kestrel serves HTTPS with the existing per-user certificate and separate listeners for the selected trusted local IPv4 adapter and an optional active Tailscale adapter, using the same configured port. Local Automatic excludes Tailscale; Automatic ranks eligible ordinary adapters before recognized virtual/VPN drivers, then prefers a gateway and Ethernet over Wi-Fi, with stable name/address tie-breaking. Explicit active adapter selection is honored; a missing adapter falls back through Automatic. Driver-description recognition is a best-effort ranking hint. Private and Domain are eligible by default. A local session grant can authorize one identifiable Public network and adapter by their Windows GUIDs. Each LAN HTTP request rechecks current eligibility, and reconciliation closes obsolete listeners. Configure > Remote access explicitly enables Tailscale, recognized by adapter metadata plus its default IPv4 range. Each network listener recovers independently; global Stop persists and closes LAN, Tailscale and Bluetooth. Both network listeners and Bluetooth serve authenticated networkConnection location hints through the same API; clients verify saved TLS identity before using a hint. Local discovery advertises only LAN. Android stores separate address slots and offers Automatic (local, Tailscale, Bluetooth), Local network only, Tailscale only and Bluetooth only. Only status recovery can change routes, never command replay. Legacy explicit Tailscale host settings migrate to Automatic LAN with Tailscale enabled. Legacy Android combined-network preferences migrate according to their saved address. See [Tailscale remote access](tailscale.md), [setup](setup.md) and [mobile connections](mobile-connections.md). Origin/Host checks, request limits and per-IP rate limiting remain.

## Mobile connections and monitoring

Manual browser pairing remains available. The desktop saves the active certificate reference in identity.json. It reuses the certificate across selected-IP changes and automatically renews it within 30 days of expiry, preserving the persisted RSA identity key. An expired certificate can renew with its existing key; a missing/unusable key requires confirmed local recovery. Android now supports QR enrollment, protected saved profiles, and explicit PC selection. The QR carries a one-use secret and exact leaf fingerprint; verification of that leaf precedes secret transmission. The phone derives its stable key pin from the TLS certificate, never discovery or an unverified payload. Shared pairing state atomically consumes both QR and manual paths. Desktop image rendering uses QRCoder; native Android decoding uses bundled ML Kit through mobile_scanner. Native Android NSD discovers _tapmypc._tcp hints; saved-pin HTTPS authentication validates candidates before updating stored addresses. Desktop advertising is limited to its selected trusted adapter. Connection preference persists, auto-starts by default, waits on unapproved Public or unidentified networks, and rebinds after network changes. Initial QR generation occurs only with no paired clients; subsequent enrollment is explicit. Authenticated status includes Bluetooth address/service metadata. Bluetooth uses the same TLS identity checks before credentials, remains usable when Wi-Fi is unavailable, and shares the remembered Start/Stop choice. First-time enrollment stays on Wi-Fi. See [Bluetooth](bluetooth.md). Android learns a SHA-256 SubjectPublicKeyInfo pin only from a verified TLS peer, stores it with the saved profile, and accepts valid renewed certificates with that same key. Legacy leaf-only profiles migrate on their next verified connection; without prior migration they need a fresh QR after renewal. Confirmed local reset creates a new key, persistently revokes all phones and invitations, and retains PC timers and connection preference. See [mobile connections](mobile-connections.md). Discovery provides address hints rather than trust; connection failure must never redirect commands to another PC. AP isolation is a reachability issue.

The Windows monitoring source reads cached PC Stats Tray snapshots on loopback. The TapMyPC API serves them through its paired connections. Android polls while its Stats tab is open and the app is in the foreground. [Hardware monitoring](monitoring-integration.md)

## Android Wake-on-LAN

Android 0.23.0 uses one WakePcEditor for direct and relay setup. It returns one
reviewed adapter/local-settings/route draft to RemotePage, which updates the
selected profile through ProfileStore. The editor retains shared relay storage
and explicit non-waking tests separately from profile settings. It does not send
wake packets. Existing profile/storage formats and wakePc dispatch are unchanged;
explicit Save synchronizes the displayed adapter across the two methods.

Windows computes a subnet broadcast address from the active LAN listener’s adapter and prefix and provides it with the adapter MAC and UDP port 9 in authenticated status. Android caches the last valid hint on that PC’s secure profile and gives saved manual values priority. The phone builds a magic packet from the configured adapter MAC and checks that its destination is on a connected Wi-Fi network. It binds the UDP socket to Wi-Fi when no VPN applies. With a VPN active, it uses Android’s normal routing for local destinations that the VPN leaves on the LAN. Destinations are limited to local IPv4 routes or the IPv4 limited broadcast. An explicit tap sends a single packet. Existing pinned HTTPS status polling confirms that the selected PC is reachable after wake. An unreachable PC stays Offline during background retries. Wake delivery feedback remains visible independently of that status.

After Windows resumes, the desktop restarts the RFCOMM listener if connections are enabled. Android discards a failed status connection and opens a fresh connection during recovery. The Windows host keeps its paired-client records, identity, and pending timers during listener recovery.

Android external wake uses an explicit per-PC `wakeRelay` binding (shared relay ID and stable target MAC) alongside existing local wake settings. Relay configurations and separate administrator credentials live in a dedicated secure-storage record; PC profiles reference them without copying credentials. `wakePc` chooses exactly the saved route. A missing/invalid binding fails without local fallback. The RecoveryGateway adapter handles challenge-response authentication, address-book tests, one send operation, and logout. A narrow native Android transport validates numeric tailnet endpoints and API paths, requires an active VPN route, binds each bounded HTTP exchange to that network, and never follows redirects or retries. The app-wide cleartext policy and PC pinned HTTPS trust are unchanged. Connection recovery independently verifies the PC; relay acceptance never marks it online. Launcher/widget actions use the same dispatcher and a bounded one-shot engine. Firmware/dashboard/telemetry remain independent of the app. See [Wake PC setup guide](wake-settings.md).

Android 0.21.0 adds an experimental [wake-only HTTPS adapter](wake-relay-protocol.md) alongside the RecoveryGateway adapter. Separate secure-storage records hold the enrolled relay ID, SPKI pin, token and optional local/remote numeric IPv4 endpoints. A native TLS context scoped to that enrollment validates the pin, certificate validity and handshake possession before sending credentials. Local preflight uses a matching Wi-Fi route and respects VPN split routing; tailnet remote endpoints require VPN routing. Only unreachable/identity-failed candidates can advance before one selected wake POST. Responses that reject authorization or protocol stop the operation, and no POST is replayed. The explicit Direct local override retains a configured relay reference. Manual trusted JSON enrollment and MAC entry work without target listing. PC trust, pairing, API and browser behavior remain separate. Android 0.22.0 adds bounded QR/document enrollment parsing with offline identity/address/target review before explicit preflight and secure storage. The Android system document picker grants access only to the selected file; a small activity-owned bridge bounds UTF-8 input without storage permission. Existing manual entry and wake dispatch are preserved. Board provisioning, credential issuance and firmware remain outside TapMyPC; the draft and certificate lifecycle remain experimental.

## Browser Wake-on-LAN relay

A paired browser can ask an awake TapMyPC host to wake another computer on its active LAN. The wake command validates a six-byte unicast MAC and builds one magic packet. The Windows sender binds its UDP socket to the current LAN adapter and sends to that adapter’s computed subnet broadcast, using port 9. The target MAC is the only client-supplied parameter. The relay is available on the local and Tailscale HTTPS listeners when the host has an active local listener with wake metadata. Activity reports the send attempt and result. The target computer’s own browser remote confirms when its API becomes reachable.

## Android home-screen controls

Android's launcher shortcuts target the currently selected saved PC. Each widget instead stores its own opaque profile ID, name, and last result. A bounded, one-shot Flutter engine reads the existing secure profiles for widget setup, Wake-on-LAN, and explicit network status refresh. Wake uses the existing sender. Refresh uses the pinned client and saved Wi-Fi or Tailscale endpoints for that PC. The launcher receives no addresses or credentials. Remote Desktop requests pass through a private Android activity to the existing Flutter viewer flow, which checks the target's authenticated status and permissions before opening it.

## Android Remote Desktop preview

The optional UltraVNC service captures the physical Windows console and handles input. The service runs separately from TapMyPC and accepts connections only from the PC itself in the supported configuration. Desktop composes the fixed loopback backend endpoint on the LAN and Tailscale API listeners. Core persists the opt-in for each paired client, owns one session across both routes, and cancels it when that permission or pairing is revoked. API authenticates the WebSocket and forwards binary bytes between it and the local backend after verifying the RFB greeting. Closing the listener also stops its active stream. A negotiated WebSocket subprotocol lets the client report successful VNC sign-in on its active socket. Core tracks the viewer for the desktop dashboard and the activity feed publishes its connection and disconnection. The dashboard offers a setup shortcut while the service or its local-only configuration is missing. Clients without the subprotocol continue streaming binary RFB. Desktop settings delegate service status, setup, repair, password reset, and capture options to the Windows adapter. An elevated action reads the publisher’s latest stable release and verifies the x64 installer’s published checksum, version, and signing publisher when the service is missing. An existing compatible service is reused. The Windows adapter writes the service INI and verifies the local listener after starting it. A private local named pipe ties the elevated process to the WPF host and delivers setup progress, any chosen password, and the generated password result. Both ends verify the peer PID. WPF offers the credential choice on fresh setup or explicit reset. The portable TapMyPC distribution downloads the installer on demand with a read timeout for stalled transfers and a bounded retry. Windows setup can also receive a user-selected installer over the verified local pipe and stages a copy before applying the same checksum, version, and publisher checks.

Flutter opens the WebSocket on the selected PC with the existing saved TLS pin and bearer credential. An Android WebView loads the bundled noVNC assets and exchanges binary data over an origin-restricted AndroidX WebKit message bridge. The pairing token and network socket stay in Dart. Optional VNC passwords are stored with the corresponding paired profile using the phone's secure storage after successful authentication. The viewer forwards input to the real Windows screen and stays open through sign-in. The viewer makes a delayed full-frame request after VNC sign-in. Windows lock and unlock update a revision in authenticated status, which prompts an immediate full-frame request and a delayed follow-up. The Flutter toolbar and options sheet control keyboard, rotation, playback audio, display scaling, stream settings, and manual refresh. Android hides system bars in the landscape viewer. The WebView reports framebuffer size, receive rate and observed encoding details, handles keyboard input, and pans the locally scaled image in Fill. Flutter persists custom stream settings, presets, and Fit or Fill on the phone. The bundled noVNC patch adds encoding preference, decoder failure reporting, and UltraVNC server-scale replies. Stream diagnostics report chroma observed in JPEG updates. The viewer waits for the first desktop frame and the initial capture to settle before restoring a saved scale. It serializes scale requests until the server acknowledges the previous resize and centers the framebuffer after the reply. A delayed scale reply triggers a full-frame request. If the reply is still pending and pixel updates stop, the viewer uses its bounded foreground reconnect to restore the selected scale. It advertises standard desktop-size updates and skips ExtendedDesktopSize because UltraVNC can report the original size through that extension after acknowledging a reduced stream size. The RFB relay carries framebuffer updates and input. A separate pinned WebSocket carries raw Opus stereo from the default Windows playback endpoint. The Windows adapter captures with WASAPI loopback via NAudio, follows multimedia default-device events, and encodes with Concentus. Core requires separate, locally granted playback permission for the paired client and ties capture to its active viewer. Android remembers the playback toggle per saved PC certificate fingerprint and applies it once the viewer connects with audio permission. It plays audio through MediaCodec and AudioTrack, with bounded audio queues on both ends. The viewer tries one automatic reconnect after an unexpected interruption of an established foreground session. A connection that has been stable for at least 30 seconds restores the retry allowance. Reconnection runs a fresh handshake and discards input from the old stream. The viewer closes when the user disconnects or the app goes to the background. See [setup](setup.md#remote-desktop-preview).

## Action feedback and presentation

Core `RemoteCommands` coordinates immediate audio/media/display commands. `ActionFeed` provides ordered, bounded activity records without referencing WPF or HTTP. `PowerScheduler` owns the shared feed and emits schedule, cancellation, execution, and failure notices. The API returns command feedback and includes recent activity in status, allowing Flutter to reuse the same behavior.

The desktop subscribes on its Dispatcher for dashboard activity and silent non-activating feedback windows. Pending power actions show a final countdown and cancellation on the PC. Presentation observers cannot fail command execution. The web client shows immediate loading, server feedback, errors, and a sticky pending-action banner. See [action feedback](action-feedback.md) for native-overlay limitations and semantics.

Account for Windows Firewall, network interface selection, and router client isolation during setup. Do not silently expose the API on every network or configure public internet access. The foreground Windows setup prompt checks for existing inbound app rules. Configure offers the same consent flow after dismissal. Administrator approval installs a rule scoped to the listener. The local route reports the PC adapter type in authenticated status for desktop and Android badges.

## Remote presence

PairingService keeps an in-memory last-authenticated timestamp and trusted listener transport per paired client. Successful API authentication refreshes it; stored pairings, rejected credentials, pairing itself, and blocked cross-origin/Host requests do not establish presence. ActiveClients expires entries after ten seconds, and revocation/desktop listener stop clear them. Presence is not persisted or returned in remote status, and introduces no new polling or mobile protocol requirement.

The desktop samples this state on its existing one-second timer. The connection card shows a neutral No phone connected badge with a disconnected icon when idle. Each active client has a name and a Bluetooth, Wi-Fi, or Tailscale badge. The badge background and outline identify the transport. The icon, label, and phone name use the theme text color. The card border uses the selected accent. The title-bar dot uses the selected accent and pulses while active and visible. The pulse animates independently of Windows visual effects, with no animation clock when hidden, minimized, or idle. Successful authentication counts even when the request later fails. Authenticated browser requests and Android availability probes also count as recent reachability.

Android supplies its OS device name (model fallback) during enrollment and as an optional bounded Base64-UTF8 X-TapMyPC-Device-Name header on authenticated requests. Only valid credentials can update their own reported label. Invalid hints are ignored, and display-name persistence failures do not reject valid commands. Local PC renaming persists NameCustomized and takes precedence; credentials and identity remain unchanged. The desktop refreshes paired names as well as additions/removals.

Bluetooth listener composition supplies RemoteTransport.Bluetooth directly to ApiHost; request headers and phone transport preferences cannot set this classification. That listener rejects radio power changes before calling Core/Windows operations. The Android view and dispatch guard also disable radio changes based on the actual active client, including Automatic fallback.

## Desktop appearance

Desktop presentation owns live accent resources, drawer transitions, and responsive layout. MainWindow.xaml defines the dashboard and drawer layouts and loads the shared control styles from Presentation/MainWindowResources.xaml. The custom companion shadow and its native input helpers have been removed after disabling them improved dragging smoothness. MainWindow does not create or synchronize a transparent shadow window. The content window stays opaque with explicit ClearType rendering and per-monitor DPI awareness.

AppearanceViewModel persists the desktop theme and accent through LocalSettings in appearance.json, separately from connection preferences and credentials. It applies the same surface and accent colors to the main window and feedback banners and supplies them to the tray renderer. Saved accent-only settings use Dark. Drawer transitions and feedback fades are always enabled independently of Windows visual effects, with no app animation setting. Legacy motion values in appearance.json are ignored; existing accents remain compatible. Shared drawer behavior supports all three panels without changing command handlers. The native tray menu uses the same bundled Inter font through a process-private GDI+ font collection, vertically centered text, and DPI-scaled rounded corners. Tray menu colors use the same palette; the multi-resolution app/tray icon is bundled locally.

## Android presentation

Flutter's main.dart initializes the app and its entry points. PcConnectionPolling owns the active API client, status cadence, route recovery, and optional device-list reads. RemotePage applies results to the selected PC session and hands connection dialogs to widgets in ui/connection_dialogs.dart. The client layer implements certificate pinning, discovery, and transport. `mobile/lib/ui/` owns the shared theme, reusable cards/sheets, dashboard navigation, feature controls, and PC-owned timer banner. It does not add Windows operations or alter the API contract.

Remote groups sound, media, and shortcuts. Devices groups displays and Bluetooth. Power groups confirmed actions and timers configurable in seconds or minutes. Android uses `supportsImmediatePower` to choose zero delay for direct Lock, Sleep, and Hibernate. The server accepts zero-delay actions separately from cancellable timers and dispatches after writing the response. The selected PC card uses the active API transport for its badge background and outline. Its badge icons and labels use the theme text color, including the disconnected icon shown when offline. Pending timers remain above bottom navigation, including their last known countdown offline. Android hides expired offline countdowns and reads authoritative timer state and server time on reconnect. Switching PCs clears pending and feedback snapshots. A successful authenticated status response establishes connectivity before optional device lists load. List failures clear the affected list, show a warning, and retry on the ten-second cadence. A failed status request or authentication rejection invalidates control. Commands are sent once.

The app bundles static Inter faces and the same five accent palettes as desktop. Appearance preferences use the separate `tapmypc.appearance.v1` secure-storage key, with serialized writes and protection against a late startup read overwriting a user's choice. App appearance and desktop appearance are independent. Motion automatically follows Android accessibility preferences, without an app-level override. Legacy saved motion values are ignored; accent preferences remain compatible. The first-connection screen uses a compact app bar and a single setup card with numbered Wi-Fi pairing instructions and one Add your PC action. Installed package metadata supplies version text in Settings > About TapMyPC and in the header after a PC is saved; the onboarding header omits it. No duplicated UI version constant is used.

## Resource expectations

The desktop host uses asynchronous listeners and targeted status checks to limit work while idle.


### Pairing protection in Windows 0.19.5

Initial enrollment opens automatically once per saved settings directory. After expiry or closure, use Show pairing QR locally. Five incorrect QR/manual attempts in a one-minute window close enrollment. Regenerating QR codes and restarting the host preserve the budget. After the window ends, reopening remains a local action. Paired phones remain usable during lockout. Pairing HTTP requests have a separate per-IP allowance from status traffic. See [pairing limits](api.md#pairing-protection-in-windows-0195).


Firewall matching uses immutable scope data for testable IPv4 addresses, CIDR/netmask ranges, ports, programs and interfaces. A matching Allow rule, possible Block rule and Windows policy restriction produce separate evidence states. Request IDs correlate client/host pairing diagnostics without recording credentials. These checks describe local evidence and do not assert end-to-end reachability.

## Adapter recovery and live diagnostics (Windows 0.19.12 / Android 0.19.10)

ConnectionListenerHost publishes a bounded snapshot of eligible physical LAN recovery candidates through authenticated status and successful enrollment. They do not represent additional active listeners. AddressSelection owns their deterministic ordering and excludes unapproved Public, virtual/VPN and Tailscale adapters. An explicit active manual selection publishes no alternatives. Android persists candidates separately from its last active LAN address, including changes that only affect alternatives. A recovery pass tries fresh discovery hints, the saved primary and authenticated alternatives, with at most four local destinations, then the separately selected Tailscale/Bluetooth routes. Saved-PC TLS verification remains mandatory before credentials, and recovery never resends commands.

The desktop discovery instance name includes its endpoint to avoid reusing an old endpoint's DNS service cache entry. Foreground Android restarts native NSD every ten seconds while the selected PC is offline; native generation guards discard late callbacks from replaced resolvers. Discovery lifecycle and endpoint advertisement events are available in diagnostics.

The Windows diagnostics window and Android diagnostics sheet refresh their snapshots every second while visible/foreground. They avoid replacing unchanged text and pause display updates while someone scrolls into history or selects text; returning to the top and deselecting resumes live display. Recording continues independently. Copy reads the current report, Clear preserves verbose mode, and viewer timers stop on close/disposal.

## Responsive fallback checks (Android 0.19.11)

Automatic keeps polling a working Tailscale or Bluetooth client while one separate status-only probe checks a preferred network route. Probes rotate through the bounded eligible candidate list on the ten-second retry cadence; local probes wait at most four seconds and Tailscale probes eight seconds. A verified candidate is adopted at a safe polling boundary, with the old connection retained while a command is busy. Failed preference checks do not mark the healthy fallback offline. Disconnect/profile replacement closes candidates and discards late results. A verified 401 still requires re-pairing, and commands are not replayed. This changes preferred-route checks while connected; initial connection or recovery after actual transport loss still follows the configured route order and wait budgets.

### Firewall evidence correction in Windows 0.19.14

A positive allowance result now requires an applicable rule with the matching desktop executable. The legacy COM view can expose unrelated packaged-app rules with no executable path; such entries cannot establish TapMyPC coverage and no longer suppress its setup prompt. This is deliberately conservative: generic global rules or unsupported forms may provide actual access without being counted as positive app-specific evidence. The status describes recognized rules, while real phone requests establish reachability. Potential Block rules are still reported conservatively.

## Security review hardening

Windows 0.19.15 bounds each API host to 64 ordinary connections and four upgrades, with finite TLS/header/idle timeouts, bounded headers and HTTP/2 concurrency. Resource limits apply before API authentication where possible; the shared core independently limits viewer/audio sessions. Browser cookie requests require an explicit browser header and same-origin Origin for mutations; Host validation includes the port. Cookie names include the stable identity-key digest and port, while actual browser cookie scope remains host-wide. Migration retains the credential to survive a lost reply and removes JavaScript storage after success. Manual browser certificate trust still differs from Android's saved pin.

LocalSettings validates persisted security records before use and preserves invalid files for explicit recovery. First-run defaults apply only to absent documents, and existing identity/device state suppresses automatic enrollment when a legacy protection document is absent. Windows-owned rule installation/removal stays in LanFirewall; SettingsViewModel coordinates the current listener target and visible cleanup status. Exact managed rule identity/scope is journaled before elevation. Cleanup is explicit and retryable, and new setup removes obsolete owned scopes. Network changes and exit never silently elevate. Expired Public grants close app access immediately but can leave a Windows allowance awaiting cleanup. Legacy, user-created and modified rules are preserved. ConnectionDiagnostics offers an allowlisted event-summary export without free-form log text.


Windows 0.19.16 normalizes null COM service and remote-port fields in the elevated firewall ownership predicate, matching the C# rule reader. The exact production PowerShell predicate is exercised by the linked-source regression test. Framework-dependent deployment requires servicing the machine's Desktop and ASP.NET Core runtimes independently of the SDK used for builds; current validation confirms the running CLR, WPF and Kestrel assemblies use 10.0.15.

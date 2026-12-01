# TapMyPC

*Your PC, a tap away.*

TapMyPC is a personal remote for a Windows PC. Use the Flutter Android app or the browser remote to manage audio, media, displays, shortcuts, and power. The C# desktop host runs in the Windows tray.

| Component | Current development version |
| --- | --- |
| Windows desktop and API | **0.19.16 (build 56)** |
| Android | **0.23.2 (build 72)** |

Android 0.23.2 opens the dedicated [Wake PC setup guide](docs/wake-settings.md) directly from wake settings. Android 0.23.1 uses wake-device labels and generic home-network/remote addresses for TMP-compatible devices; RecoveryGateway retains its Tailscale-specific address. Android 0.23.0 combines direct and relay wake under Settings > Wake PC, with a shared PC adapter, retained local network details and explicit route selection. Android 0.22.4 adds spacing between relay import buttons and padding around dialog actions. Android 0.22.3 shortens relay setup, labels both options TMP-compatible relay and RecoveryGateway, and adds a repository link for setup/compatibility guides. Android 0.22.2 clarifies relay setup with guided access/adapter/test sections, collapsed advanced credentials, address guidance and an explanation of fixed protocols. Android 0.22.1 prevents editor changes while relay enrollment is loading. Android 0.22.0 adds reviewed secure-relay QR/file enrollment, retained advanced manual setup, and in-app setup help. Existing credentials and wake behavior are preserved. Android 0.21.0 adds an experimental wake-only HTTPS relay with enrolled identity verification, automatic local/remote preflight selection and a direct local override that retains relay settings. Stock RecoveryGateway remains supported. The new protocol needs compatible firmware and trusted credential enrollment; certificate lifecycle management remains experimental. Android 0.20.0 introduced **Settings > Wake relay**, shared secure relay credentials, per-PC target selection, and non-waking connection tests. The initial RecoveryGateway-compatible adapter uses a numeric Tailscale address over an active Android VPN route. Power, launcher shortcuts, and widgets use the explicitly saved wake route; requests are never replayed and PC readiness still requires pinned authentication. Relay wake from Sleep and subsequent app reconnection were confirmed on an Ethernet-connected laptop. Hibernate wake failed on that laptop. A separate Wi-Fi desktop subsequently passed owner-reported local/remote Sleep wake and Hibernate wake; shutdown wake failed on that desktop. See [relay setup and limits](docs/wake-relay.md).

Windows 0.19.16 fixes managed firewall cleanup when Windows COM reports an unset service as null. Live Windows validation exposed the mismatch; the production script now normalizes null service/remote-port fields, with a regression test against that exact script. Targeted validation now includes real elevated rule replacement/cleanup, interrupted-journal recovery, physical LAN/Tailscale viewer/audio revocation and stalled-reader cancellation.

Windows 0.19.15 adds bounded listeners, strict security-settings validation, browser HttpOnly-cookie authentication with legacy migration, ownership-tracked firewall cleanup, and a shareable diagnostics event summary. Android remains unchanged; native pinned bearer authentication and command recovery are preserved.

Windows 0.19.14 requires a matching executable for positive firewall allowance evidence. Rules exposed without an executable path, including packaged-app entries, no longer incorrectly suppress TapMyPC’s setup prompt.

Windows 0.19.13 logs Bluetooth API request IDs, elapsed times and listener/stream events. Android 0.19.11 checks one preferred route separately while maintaining live status on working Tailscale/Bluetooth connections, and labels Bluetooth diagnostic requests directly.

Windows 0.19.12 and Android 0.19.10 add authenticated alternative LAN recovery hints, refresh Android discovery during offline recovery, and update diagnostics live while open. Hints do not open extra listeners or approve Public networks. Automatic Ethernet-to-Wi-Fi and return were verified on the owner’s home network; broader disruption tests remain.

Windows 0.19.11 and Android 0.19.9 explain that router or guest Wi-Fi isolation can prevent local access, alongside address, firewall and VPN checks.

Windows 0.19.10 offers Public network approval directly in pairing with an explanation of local exposure and session lifetime. The pairing panel distinguishes paused connections from waiting for network approval.

Windows 0.19.9 ranks eligible wired LAN adapters before Wi-Fi when both have gateways, with recognized virtual/VPN drivers last. Android 0.19.8 prioritizes fresh discovery, learns recovery routes at pairing, bounds status probes and reuses healthy Tailscale connections.

Android 0.19.7 accepts an IP alone for manual pairing, adds HTTPS automatically, and uses port 45831 or a saved recovery port unless an explicit port is supplied.

Android 0.19.6 clarifies the manual address field and validates the full HTTPS address and port before connecting.

Windows 0.19.8 keeps diagnostics open alongside the main window, so connection tests can continue while logging is enabled.

Windows 0.19.7 and Android 0.19.5 add Clear logs to connection diagnostics. Clearing removes local history and preserves the active verbose session.

Windows 0.19.6 groups the manual pairing fingerprint with its address and code, reports firewall rule evidence and restrictions, and records diagnostic request IDs. Android 0.19.4 adds the same IDs to enrollment logs and actionable network failure explanations.

Windows 0.19.5 persists pairing attempt limits across restarts, requires local reopening after initial enrollment, and isolates pairing HTTP limits from status traffic.

Windows 0.19.4 uses the supplied Configure icons. Android 0.19.3 and Windows 0.19.4 reduce the Ethernet badge icon to match the other connection badges.

Version 0.19.2 reorganizes desktop Configure by task, adds firewall status cues and a dedicated diagnostics window, and uses the solid Ethernet icon on Windows and Android.

Version 0.19.1 adds a firewall setup prompt, PC adapter badges, and visible verbose logging controls on both clients.

Windows 0.19.0 selects eligible adapters before ranking them and offers scoped firewall setup and session-only Public network approval. Both apps include local connection diagnostics under Advanced.

Windows 0.18.0 adds a browser Wake PC action through another awake TapMyPC host on the target’s LAN and refreshes PC stats while the panel is open.

Android 0.18.4 clarifies the QR pairing review and adds availability dots to the PC picker.

Both apps include **About TapMyPC** with app and build information, setup help, third-party notices, and a link to the GitHub repository. Open it from **Settings** on Android or the **Configure** drawer on Windows.

## Screenshots

**Windows dashboard** · Pair a phone, see connection status, and manage Remote Desktop.

<img src="docs/screenshots/windows-dashboard.png" alt="TapMyPC Windows dashboard with a phone connected over Wi-Fi" width="750">

**Android** · Control sound and media, launch shortcuts, and set PC power timers.

<img src="docs/screenshots/android-remote.png" alt="TapMyPC Android Remote tab with volume, media controls, and app shortcuts" width="265"> <img src="docs/screenshots/android-power.png" alt="TapMyPC Android Power tab with a 30-minute sleep timer and cancellation controls" width="265">

Screenshots use demo devices and connection details.

## Get started

1. [Build and run the Windows host](docs/setup.md#build-and-launch), or [apply a staged desktop update](docs/setup.md#apply-a-staged-update).
2. [Build the Android app](mobile/README.md#development). Put your phone and PC on the same trusted network, open TapMyPC on the PC, and pair from the phone with **Add PC → Scan PC QR**. The [browser remote](docs/setup.md#connect-a-phone) uses the displayed HTTPS address and a one-time code.
3. Leave Android on **Automatic** to prefer the local connection and try other saved routes when needed. See the [connection guide](docs/tailscale.md#connection-choices).

## Connect and wake

- On the **local network**, use Android or a browser to control your PC.
- To use **Tailscale**, enable **Allow access through Tailscale** under **Configure → Remote access** on Windows. Android can then control the awake PC from another network or cellular while local access stays available. [Tailscale setup](docs/tailscale.md)
- After pairing over Wi-Fi, select **Bluetooth only** in Android connection settings. TapMyPC waits for system pairing before switching. Confirm the matching code on the phone and PC if prompted. [Bluetooth setup](docs/bluetooth.md)
- To use **Wake-on-LAN**, join the PC’s local Wi‑Fi, then select **Power → Wake PC** once the selected PC shows **Offline**. Set or review the adapter details in **Settings → Wake-on-LAN**. The PC must support wake in its current power state. [Wake-on-LAN setup](docs/setup.md#android-wake-on-lan)

Android saves profiles separately for each PC. Reconnection verifies the saved PC identity before sending credentials. The Windows host owns power timers.

On supported Android launchers, long-press TapMyPC for the selected PC’s Wake and Remote Desktop shortcuts. Add a TapMyPC Controls widget to the home screen to choose a paired PC and access Wake PC, Desktop, and Refresh. [Home-screen controls](mobile/README.md#home-screen-controls)

Windows and Android use the theme text color for connection badge icons and labels, including when offline. Badge backgrounds and outlines identify Wi-Fi, Tailscale, and Bluetooth. On Windows, active phone names use the theme text color and the outer card border uses the accent. [Connection status](docs/setup.md#phone-names-and-connection-feedback)

Android lets you set power timers in seconds or minutes. With an updated Windows host, Android sends Lock, Sleep, and Hibernate immediately after confirmation. [Power actions and timers](docs/setup.md#timers-and-controls)

On Android, open **Stats** to see hardware readings. On the PC, run PC Stats Tray 0.7.1 or newer and select **Show Stats → Local apps**. Check the collector status in TapMyPC Desktop under **Configure → Hardware monitoring**. [Hardware monitoring](docs/monitoring-integration.md)

The experimental Android **Power → Open desktop** viewer shows and controls the Windows console over Wi-Fi or Tailscale. TapMyPC for Windows downloads the latest stable UltraVNC installer when needed, supports using an installer downloaded from the official site, and manages the local capture service and viewer password. The dashboard offers Remote Desktop setup and identifies the connected viewer once the service is configured and the phone reports successful VNC sign-in. Android offers automatic fullscreen in landscape, a toolbar with keyboard, rotation and PC audio, and Fit or pannable Fill. Open the viewer options for presets, saved custom stream settings, live stream diagnostics, and a reset to the default settings. The viewer attempts to reconnect after an unexpected interruption. The viewer automatically requests a full frame after connection and when Windows changes desktops. With both apps updated, a locally authorized phone can play audio from the default Windows output during a viewer session and remember its audio choice for that PC. [Remote Desktop setup](docs/setup.md#remote-desktop-preview)

## Development

The Windows host uses the .NET 10 SDK version in `global.json`. Run from the repository root.

```powershell
dotnet build TapMyPC.sln -c Release -m:1
dotnet test TapMyPC.sln -c Release -m:1
dotnet run --project src/TapMyPC.Desktop -c Release
```

See the [Android build guide](mobile/README.md#development), the [simulator](docs/setup.md#simulator), and the [documentation index](docs/README.md) for setup, architecture, and the API contract.

To package a build from GitHub, open **Actions → Build TapMyPC → Run workflow** and choose Windows, Android, or both. A test run puts the packages under **Artifacts** on the workflow run. Published downloads appear under **Releases**. Extract the Windows ZIP once and open `TapMyPC.exe`. It requires both the .NET 10 Windows Desktop and ASP.NET Core runtimes. Keep both on the latest security patch; this validation used 10.0.15. Updating a development SDK does not update a separately installed app’s shared runtime.

## License

TapMyPC is available under the [MIT License](LICENSE). Bundled components retain their [third-party licenses and notices](THIRD_PARTY_NOTICES.md).

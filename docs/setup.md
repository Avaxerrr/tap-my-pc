# Setup and operation

## Versions and QR visibility

Current development versions are Windows desktop/API **0.19.16 (build 56)** and Android **0.23.2 (build 72)**. Open **About TapMyPC** in the Windows **Configure** drawer or Android **Settings** to copy version information, read the setup guide, view third-party licenses, or open the GitHub repository. Android includes the connected PC host version when available. The Android PC picker shows a green dot for connected or available PCs and a gray dot when a PC is unavailable. The phone learns wake settings from Windows 0.9.0 and newer and supports manual settings with earlier builds.

Windows 0.19.16 fixes managed firewall cleanup when Windows COM reports an unset service as null. Live Windows validation exposed the mismatch; the production script now normalizes null service/remote-port fields, with a regression test against that exact script. Targeted validation now includes real elevated rule replacement/cleanup, interrupted-journal recovery, physical LAN/Tailscale viewer/audio revocation and stalled-reader cancellation.

Windows 0.19.15 adds bounded listeners, strict security-settings validation, browser HttpOnly-cookie authentication with legacy migration, ownership-tracked firewall cleanup, and a shareable diagnostics event summary. Android remains unchanged; native pinned bearer authentication and command recovery are preserved.

Windows 0.19.14 requires a matching executable for positive firewall allowance evidence. Rules exposed without an executable path, including packaged-app entries, no longer incorrectly suppress TapMyPC’s setup prompt.

Windows 0.19.13 logs Bluetooth API request IDs, elapsed times and listener/stream events. Android 0.19.11 checks one preferred route separately while maintaining live status on working Tailscale/Bluetooth connections, and labels Bluetooth diagnostic requests directly.

Windows 0.19.12 and Android 0.19.10 add authenticated alternative LAN recovery hints, refresh Android discovery during offline recovery, and update diagnostics live while open. Hints do not open extra listeners or approve Public networks. Automatic Ethernet-to-Wi-Fi and return were verified on the owner’s home network; precise recovery timing and broader device coverage remain matrix checks.

The desktop starts connections automatically on a Private/Domain network unless previously paused. The first QR appears automatically and hides after pairing. Use Add another phone for a new QR. Browser address and manual-code fallbacks are collapsed under optional details.

Desktop metadata is derived from `Version` and `BuildNumber` in `Directory.Build.props`; Android has its own declaration in `mobile/pubspec.yaml`. Version numbers need not match across the two apps when API compatibility is unchanged.

Android offers long-press actions and a configurable TapMyPC Controls widget on supported launchers. [Home-screen controls](../mobile/README.md#home-screen-controls)

## Phone names and connection feedback

The desktop connection card shows each active phone's name and its latest authenticated connection. Windows and Android use the theme text color for connection badge icons and labels. The badge background and outline identify Wi-Fi, Bluetooth, or Tailscale. Idle and offline badges use a disconnected icon. On Windows, phone names use the theme text color and the outer card border uses the accent. The network address and Bluetooth readiness lines describe the available listeners. Existing phones update their name on their next authenticated request after the Android update.

To customize a name, open Configure > Authorized phones, select the phone, edit Phone name, and select Save phone name. The override remains local to this PC and is not overwritten by the phone.

The mobile Devices tab shows PC Bluetooth: On/Off. Local network and Tailscale offer Turn off when on and Turn on when off. Bluetooth connections disable these changes with a switch-to-network message; unknown/unavailable/mixed states also prevent changes.

## Bluetooth secondary connection

Start connections on the PC with Bluetooth on. Connect Android over Wi-Fi once to save the verified PC’s Bluetooth address. In Android **Settings > Connection**, choose **Bluetooth only**, allow Nearby devices, and confirm the matching system code on both devices if prompted. TapMyPC keeps the previous connection mode if pairing fails. After setup, **Automatic** can use Bluetooth as a fallback. Windows re-advertises the Bluetooth service after waking when connections are enabled. See [Bluetooth setup and limitations](bluetooth.md).

## Certificate renewal and recovery

Certificates renew automatically within 30 days of expiry using the same PC identity key. An expired certificate can also renew when its private key remains available. Install/update Android first and let it connect once to learn the key before updating a PC whose certificate is near expiry; old leaf-only profiles otherwise require a fresh QR after renewal.

For a missing/unusable PC key, open Configure > Connections > Reset connection identity and confirm Reset and revoke all phones. All phones must pair again. Pending timers, shortcuts, preferences, and the remembered Start/Stop choice remain. On Android select that PC and use Settings > Re-pair selected PC, then scan/confirm the new QR or use its new manual fingerprint/code. Other saved PC profiles remain.

Reset also works while connections are paused. If the network is unavailable/untrusted, reconnect to a trusted network and start connections before pairing. Check an incorrect PC/phone clock before resetting: certificates outside their validity dates are rejected. Browsers need a new manually verified self-signed certificate exception after renewal/reset. See [connection trust and migration](mobile-connections.md#certificate-renewal-and-recovery).

## Build and launch

Development requires Windows and the .NET 10 SDK. The repository pins SDK 10.0.115 with patch roll-forward. NuGet restores QR rendering and mDNS support along with test dependencies.

```powershell
dotnet build TapMyPC.sln -c Release -m:1
dotnet test TapMyPC.sln -c Release -m:1
dotnet run --project src/TapMyPC.Desktop -c Release
```

Normal launch resumes the remembered connection preference (enabled by default). Stop connections persists a pause across launches; Start connections resumes it. Closing the settings window hides it; the app stays in the tray. Double-click the tray icon or use Settings to reopen it. Exit from its tray menu stops the listener and cancels all pending timers. A second instance exits rather than creating another listener.

## Connect a phone

1. Use the same trusted home network on the phone and PC. Internet access is unnecessary. Guest networks or router client isolation may prevent connection.
2. The dashboard automatically detects an active private IPv4 address, preferring a gateway-capable adapter and then Wi-Fi. Use Advanced settings only to override it. `127.0.0.1` is available there for debugging and works only on the PC itself. If no network address exists, the app explains the problem instead of silently falling back to localhost.
3. Connections start automatically on trusted Windows Private/Domain networks, unless previously paused. Select Start connections to resume. The initial port is 45831 and the local listener binds only to the selected LAN address; the separate Tailscale opt-in adds its adapter on the same port.
4. Complete the HTTPS identity check below and any required local firewall setup.
5. Open the displayed HTTPS URL on the phone, generate a pairing code on the PC, and enter it with a device name on the phone. Commands show sending/result notifications; pending power actions have a visible countdown and cancellation on both devices.

Address selection is refreshed on network changes and every ten seconds. The listener restarts automatically on the selected trusted address while enabled; it stops on an untrusted network. A deliberate Stop connections remains paused. Old settings from the first prototype migrate to Automatic selection; new explicit debugging overrides are retained.

Codes last five minutes, accept one successful pairing, and close after five incorrect attempts. Generate another code for each additional phone. Up to 20 clients may be paired. A successful browser pairing stores its credential in a Secure, HttpOnly, SameSite=Strict cookie for up to one year. JavaScript does not receive the new credential. Existing localStorage credentials migrate automatically after authentication and are then removed from both historical storage keys. Migration retains the pairing and permissions, and can be repeated after a lost reply. Private browsing or clearing site data loses the cookie.

Select a paired device on the PC and revoke it to invalidate its credential immediately. Forget this connection clears the browser cookie through a same-origin request to the PC, so the PC must be reachable. It does not revoke a credential copied before migration; revoke the paired device on the PC to invalidate every copy. A cookie is named for the PC identity key and port; changing the port requires browser pairing at the new origin, as with the previous localStorage flow. Cookies are host-scoped and browsers send them across HTTPS ports on the same host; do not treat ports as separate security boundaries.

### Browser connection and wake test

Open the PC’s HTTPS address and select **Connection & wake test → Check connection**. An API response before pairing confirms reachability from that browser. Open the same address on Android to check the phone’s Wi-Fi path when QR enrollment times out. After pairing, the panel shows the host version, listener addresses, last successful status time, and recent activity. It also shows the LAN adapter’s wake MAC and destination when the host provides them.

For a wake test, run TapMyPC 0.18.0 or later on the workstation and a second awake Windows PC on the same LAN. Enable local network connections on the sender. Open and pair with both PCs’ browser remotes in separate tabs. Copy the workstation’s **Wake adapter MAC** while it is awake. Put the workstation to sleep, then enter its MAC and select **Wake PC** on the sender’s tab. The sender reports that it sent the packet. Switch to the workstation’s tab to check for reconnection.

**PC stats** appears after pairing and refreshes every five seconds while open in a visible tab. It shows readings from PC Stats Tray (**Show Stats → Local apps**) on the PC whose page you opened. **Refresh stats** requests a fresh sample on demand. Power timers accept minutes or seconds.

## Pair the Android app with QR

1. Open the desktop app on a trusted network. Resume Start connections if previously paused.
2. The initial QR appears automatically when no phones are paired. For an additional phone select Add another phone. The QR and browser fallback code expire after five minutes and permit one successful pairing.
3. On Android select Add PC, then Scan PC QR. Allow camera access when Android asks.
4. Scan the QR displayed by your PC. On the review screen, check its name and address, then select **Pair with this PC**. Use **Scan a different QR** to change the PC before pairing. The app verifies the embedded certificate fingerprint before sending its one-time secret.
5. The QR hides after pairing. Android saves the credential securely, discovers saved PCs, verifies the certificate, and reconnects automatically. Use the PC selector to choose another independently paired PC; the selection is remembered.

Manual setup remains under Enter details manually. If camera access is denied, enable it in Android settings or use manual setup. Regenerate on the PC if a QR expires or was used. Stopping the host closes outstanding invitations. Ordinary saved-address reconnects do not require a new QR.

## Automatic reconnection and isolated networks

Android QR enrollment, saved PC selection, native mDNS discovery, certificate reuse across IP changes, and remembered connection startup are implemented. The browser continues using its existing manual code flow. Existing pairings already create persistent credentials; ordinary reconnects do not inherently require a new code.

Public/guest Wi-Fi may allow internet while blocking direct phone-to-PC traffic through AP/client isolation. Saved credentials, QR scanning, or a correct IP cannot override that block. If only discovery is blocked, a reachable direct address may work. A timeout alone does not identify isolation conclusively.

Use a network you control for initial pairing. For access from another network or cellular, enable the optional Tailscale listener while the paired PC is awake. Hotspot and USB networking still need device testing. Do not expose the command port publicly or disable firewall protections as a workaround. [Tailscale setup](tailscale.md) · [Mobile connection limits](mobile-connections.md)

For Android **Stats**, update the Windows TapMyPC host and run PC Stats Tray 0.7.1 or newer. Select **Show Stats → Local apps** and keep the default port, 4587. [Hardware monitoring](monitoring-integration.md)

## Android Wake-on-LAN

Use the dedicated [Wake PC setup guide](wake-settings.md) for current direct and wake-device instructions. Android 0.23.2 opens it directly from **Wake PC setup guide** in the app.

Android 0.23.1 calls the sender a wake device. **Compatibility type** offers **TMP-compatible device** and **RecoveryGateway**. TMP-compatible setup uses **Home-network address** and **Remote address** (HTTPS IPv4), with Tailscale as an example; RecoveryGateway still requires **Tailscale address**. This is a terminology change, not a new VPN integration.

Android 0.23.0 combines direct and relay setup in **Settings > Wake PC**.
Choose the PC adapter once, then **Direct local Wi-Fi** or a saved relay. Direct
wake exposes broadcast address and UDP port under **Local network details**;
relay wake exposes access import, manual settings and a non-waking connection
test. Both **TMP-compatible relay** and **RecoveryGateway** remain available.
**Setup & compatibility guides** opens the TMP repository for now. Save applies
the shared adapter and selected method; Back discards the draft. Switching methods
retains local network details and saved relay access. No automatic wake fallback.
For relay setup, see [relay configuration and limits](wake-relay.md).

1. Start the updated, paired PC app while the PC is awake. Select that PC in Android and wait for it to connect. TapMyPC saves the MAC and subnet broadcast address of the active local adapter with UDP port 9.
2. In **Settings > Wake PC**, check the adapter and choose **Direct local Wi-Fi**. Expand **Local network details** for broadcast address and UDP port. Manual settings take priority; **Use automatic** resets the draft to the PC’s detected values. Press **Save** to apply, or **Back** to discard.
3. Connect the phone to the PC’s local Wi-Fi, then put the PC to sleep. Wait for TapMyPC to show **Offline**, then open **Power** and tap **Wake PC**.
4. Confirm that the PC resumes and TapMyPC reconnects. Repeat from hibernate.

Wake PC is enabled when the selected PC is offline and has usable settings. The Power screen explains when the PC is still connected or needs wake settings. The wake button sends one UDP magic packet per tap. With a VPN active, the phone uses Android’s normal routing for destinations on the connected Wi-Fi subnet that the VPN leaves on the LAN. Once a connection attempt fails, the app shows **Offline**. After sending a packet it shows **Wake packet sent. Waiting for PC…** and reports the PC back online after an authenticated status response. Wake support depends on the PC, network adapter, firmware settings, and power state.

## Remote Desktop preview

The Android viewer shows the physical Windows session, including a locked screen and the desktop after sign-in. It uses TapMyPC pairing over the current Wi-Fi or Tailscale route. Windows 0.13.0 and Android 0.12.0 are required.

1. On Windows 0.15.2 or newer, select **Set up** on the **Remote Desktop** dashboard card, then **Set up Remote Desktop** in settings. Enter a viewer password or use **Generate password** to fill the field. **Show password** reveals the entry. Select **Continue**, then approve the Windows administrator prompt. On x64 Windows, TapMyPC checks the official UltraVNC downloads page for the latest stable version when the service is missing. Setup verifies the x64 installer’s published SHA-256 checksum, signing publisher, and version before running it. It then disables the installer’s inbound VNC firewall rules, configures the service for `127.0.0.1:5900`, and starts it. TapMyPC itself still runs from the extracted folder. TapMyPC installs silently and displays download progress and setup stages. **Copy** is available in its generated-password dialog. Repairing an existing service keeps its viewer password. [UltraVNC downloads](https://uvnc.com/downloads/ultravnc.html)
2. In TapMyPC on Windows, open **Configure → Authorized phones**, select the phone, and turn on **Allow Remote Desktop for this phone**. Existing pairings start with this permission off.
3. On Android, open **Power → Open desktop** while connected to the PC. Enter the UltraVNC password, optionally use **Show password** to verify it, and select **Remember for this PC** if you want the app to reuse it. Android saves it securely after a successful connection. To remove it or replace an older credential, open the viewer’s menu and select **Forget saved VNC password**. Enter your Windows sign-in credentials on the Windows screen if prompted.
4. Use the toolbar to type, rotate, play PC audio, or disconnect. Landscape hides Android's system bars and collapses the toolbar into a **Show viewer controls** button. An Android edge swipe reveals the system bars temporarily. Portrait restores the regular toolbar. **Remote Desktop options** includes **Fit**, **Fill**, stream settings, **Refresh screen**, and **Send Ctrl+Alt+Del**. Fit shows the entire desktop. The phone remembers Fit or Fill, and the viewer centers the image on open, when the display mode changes, and when the stream size changes. Use the horizontal or vertical scrollbar to pan any cropped area in Fill. Touching the desktop still controls Windows.
5. To try the viewer from outside the home network, use [Tailscale](tailscale.md) while the PC is running. Away-from-home wake can use a separately configured [always-on relay](wake-relay.md) on the PC's home network. With **Direct local Wi-Fi** selected, Wake PC continues to send locally. The first viewer targets lock and resume of an existing session.

On Windows 0.16.8 or newer, slow installer downloads continue while data arrives, and TapMyPC retries temporary interruptions. On Windows 0.16.9 or newer, **Download UltraVNC manually** appears if the automatic download fails and opens the official site. If you already have the latest stable x64 setup file, choose **Use downloaded installer** to finish setup. TapMyPC still needs to reach the official site to verify the file before applying its local-only configuration.

The Windows dashboard always shows the **Remote Desktop** card. It offers **Set up** until the local-only service is configured. After setup, it shows readiness and offers a **Settings** shortcut. **Connected** identifies the phone once Android 0.14.1 or newer reports successful VNC sign-in. Earlier phone versions can still stream.

Use the settings card to start, stop, or repair the service and reset the viewer password. For a reset, enter a custom password of 1–8 printable ASCII characters or generate one, then select **Save password**. **Max capture FPS** and **Keep wallpaper while connected** apply to this PC. **Diagnostics** shows the server version and listener status. Saving settings or resetting the password restarts a running capture service and disconnects the viewer. After changing the password, use **Forget saved VNC password** on a phone that saved the old one, then reconnect with the new password.

Setup stages the installer at a temporary `C:\Program Files\TapMyPC-Setup-<random ID>\UltraVNC.exe` under the Windows Program Files folder. Setup cleans up the installer and the empty staging folder at the end. The installed server uses `C:\Program Files\uvnc\UltraVNC` and keeps its settings in `C:\ProgramData\UltraVNC\ultravnc.ini`.

Android requests a follow-up full frame one second after VNC sign-in. When authenticated PC status reports a Windows lock or unlock, the viewer requests a full frame immediately and again after one second. Use **Refresh screen** if black patches persist.

The options sheet reports the received stream resolution, screen receive rate and update rate. Expand **Stream details** for observed RFB encodings, JPEG chroma when a JPEG is received, and the audio format when available.

Choose **Save data**, **Balanced**, or **Sharper** to set JPEG quality and compression together, or adjust those levels independently in **Advanced stream settings**. The phone saves the preset and individual settings. Pick a preferred encoding, including lossless ZRLE. The viewer requests full color and shows JPEG and compression controls according to the selected encoding. Automatic and Tight use compression levels 1–9 for decoder compatibility. Zlib also accepts level 0. Tight color JPEG updates from UltraVNC 1.8.3.2 use 4:2:0 chroma. **Reset stream settings** saves Automatic encoding, Balanced quality, and Original resolution. **Server-side stream scale** requests a smaller framebuffer from UltraVNC without changing Windows display settings. Check **Stream resolution** for the actual size after the request or when reopening with the saved scale. If the new size is slow to confirm, the viewer requests a fresh frame. It reconnects at the saved scale if the resize stays pending and desktop updates stop. The screen receive rate varies with screen activity and encoding.

After an unexpected interruption of an established session, Android tries to reconnect in the foreground using the same pinned PC identity and saved stream settings. If it drops again immediately or sign-in fails during recovery, check the displayed reason. Recoverable failures offer **Reconnect** and **Reset stream settings and reconnect**.

### Play PC audio on Android

1. With Windows and Android 0.16.0 or newer, open **Configure → Authorized phones** on Windows, select the phone, and turn on **Allow Remote Desktop audio for this phone**. This permission is off for existing and new pairings until allowed on the PC.
2. Open the Android Remote Desktop viewer over Wi-Fi or Tailscale. In the viewer toolbar, tap **Play PC audio**. Audio starts off until you enable it for that PC. Android 0.17.5 and newer remember the choice and resume audio in future viewer sessions if the PC still grants permission. Use the phone’s media volume for its copy of the sound.

TapMyPC follows the default Windows playback output, including changes between devices during the session. The PC keeps its current playback device and volume. Apps routed exclusively to other outputs play there. Playback sharing stops when the toggle is turned off, the viewer closes, or permission is removed. The separate audio stream uses Opus stereo. Protected audio may be silent. [Windows loopback capture](https://learn.microsoft.com/en-us/windows/win32/coreaudio/loopback-recording)

For manual UltraVNC setup, use Windows service mode on `127.0.0.1:5900` with **Loopback Only**, **Password required**, and a separate VNC password. Disable the HTTP viewer, file transfer, and MS-Logon. Restart the service after saving a password change.

## HTTPS identity and certificates

The prototype creates an initial self-signed, one-year certificate in Current User / Personal, then persists its thumbprint in identity.json and reuses that exact certificate across address changes. Certificates renew automatically with the same identity key within 30 days of expiry, including recovery from expiry when that key is usable. A missing/unusable key fails closed and requires confirmed local identity reset and re-pairing. Its private key stays in the Windows user key store. No root certificate is trusted automatically, and the app does not run an HTTP fallback.

A phone browser will initially show a certificate warning. Before making a site-specific exception, verify that the address is the one displayed by the PC and compare the certificate's SHA-256 fingerprint with settings where the browser exposes it. Use Export public certificate if a trusted transfer or certificate inspection is needed; the exported `.cer` contains no private key. If the phone cannot verify the certificate identity, complete that setup separately rather than treating encryption alone as proof of identity. Do not broadly disable certificate validation.

Browser certificate inspection and exception controls vary. An IP change or certificate renewal may require a new browser exception. Verify the fingerprint on the PC before accepting it. HttpOnly cookies reduce JavaScript-readable credential exposure, but cannot protect a browser that mistakenly trusts an attacker at the saved host or a compromised same-origin page. Android remains the client with independent saved-key verification before credentials. Before sending credentials, Android verifies the exact certificate during enrollment and uses the saved certificate or verified identity-key pin on reconnection. [Certificate renewal and recovery](mobile-connections.md#certificate-renewal-and-recovery)

## Windows Firewall

On a fresh PC, check the adapter and address on the dashboard. When the app finds no matching inbound rule, it offers firewall setup in a popup while the main window is active. Select **Yes** to request administrator approval. Cancelling the administrator prompt leaves setup available for retry. After dismissing the popup, use **Configure → Connections → Set up firewall access**. TapMyPC creates an ownership-marked inbound TCP rule for the running executable, selected interface, local IPv4 address, port, profile and local subnet. Recognized existing inbound application or port rules can satisfy the rule check. The app reports matching rules separately from possible Block rules, inbound policy restrictions, disabled firewall and unavailable checks. Approval persists while a matching rule covers the listener. Moving the executable or changing the address, port or network may require setup again; actual reachability depends on Windows policy and the router.

Private and Domain networks are eligible by default. For a Public network you control, use **Configure → Connections**, select the adapter if necessary, then choose **Allow this Public network**. Approval is tied to the Windows network and adapter identifiers and ends when connections stop, the app exits, or the network can no longer be identified. Revoke it in the same section. App approval immediately controls requests and listener lifetime. Windows allowances need a separate elevated change: Configure → Connections shows obsolete app-managed rules and offers **Remove obsolete app rules** after a Public grant ends, connections stop, or the executable/listener scope changes. New setup also removes obsolete owned scopes in the same approved operation. Cancelling cleanup leaves a visible retry; it does not restore app access. No elevation prompt appears automatically on network changes or app exit. On the next launch, expired Public-session rules are identified for cleanup. Older allowances and user-created/Windows-generated rules are preserved; review those manually in Windows Firewall. Ownership is journaled in firewall-rules.json before creation. Modified or conflicting same-name rules are preserved for manual review. Cleanup cannot be verified if that journal is missing or damaged.

To investigate a failed scan, open **Connection diagnostics** under Advanced on both devices (also under **Add PC** on Android). Start verbose logging, retry once, then refresh and copy each report. Both apps show the local time when verbose logging will stop. You can stop it early. Local network badges identify the PC’s Ethernet or Wi-Fi adapter when the host reports it. Full reports include local addresses, adapter names, timestamps and local error details. The request-logging paths do not include pairing codes, QR secrets, bearer credentials or VNC passwords. On Windows, **Copy event summary** exports only structured connection timestamps, route labels, operation/status, request IDs and elapsed times; it omits addresses, names and free-form details. **Copy full log** retains local troubleshooting details. Windows keeps two bounded log segments in its settings directory and Android uses a bounded app-cache file.

Localhost testing needs no inbound LAN rule. If the phone cannot connect, check the selected address and network isolation before adding a rule. Automatic discovery uses mDNS UDP 5353 on the selected trusted adapter; if blocked, saved/direct addresses remain usable when TCP is reachable. The app does not open that firewall port automatically.

On a trusted home network configured as Private, allow the published executable's TCP port for the Private profile and LocalSubnet only. Run the example below in an elevated PowerShell session.

```powershell
$remoteExecutable = (Resolve-Path '.\artifacts\publish\TapMyPC\TapMyPC.exe').Path
New-NetFirewallRule -DisplayName 'TapMyPC - home network' -Direction Inbound -Action Allow -Program $remoteExecutable -Protocol TCP -LocalPort 45831 -Profile Private -RemoteAddress LocalSubnet
```

Scope LocalAddress to the chosen Wi-Fi address as well if desired. Update the rule if the executable location or port changes. Use the guided setup for an explicitly approved Public network. Keep router port forwarding disabled.

## Timers and controls

- Volume is 0–100; mute uses an explicit true/false state.
- Volume up/down buttons send standard Windows volume keys, requesting the native system overlay where Windows displays it. Step size and overlay visibility are controlled by Windows; they are not fixed five-percent operations. Slider/mute changes retain direct, explicit state setting. Volume adjustments do not show a custom PC notification; slider changes may not display a native flyout. Mute/unmute and errors still show compact custom feedback. Phone feedback and dashboard activity are retained for every action.
- Media commands send standard Windows media keys. The active media application decides how to handle them. Current track metadata is not implemented.
- Display-off affects connected monitors through the Windows display-power message. Input/activity may wake them.
- All power actions require confirmation. With Windows 0.10.0 or newer, Android runs Lock, Sleep, and Hibernate immediately after confirmation. Older Windows hosts use the previous three-second countdown. Restart and Shut down keep a ten-second cancellation window.
- In Android **Power > Set a timer**, enter seconds or minutes and choose the action. The field starts at 30 minutes. Scheduled Lock, Sleep, and Hibernate accept 3 seconds to 24 hours. Scheduled Restart and Shut down accept 10 seconds to 24 hours. A timer stays visible while counting down offline and hides when due. The next authenticated status refresh supplies the current timer state.
- Silent TapMyPC notifications show remote activity without activating the window. The final ten seconds of a pending power action show a cancel button. The main-screen Show command notifications switch can disable these custom notifications. This does not disable Windows' own media/volume overlays. Exclusive-fullscreen apps may cover these notifications.
- There is one pending power action. Cancel it before scheduling a different one. The timer runs on the PC after browser disconnection and after stopping the API listener.
- Exiting the process cancels the timer. Timers are not persisted, do not wake a sleeping PC, and cannot be canceled once execution begins.
- Shutdown/restart never pass `/f`. Windows or unsaved work may block the transition. Sleep/hibernate use the existing user shutdown privilege, enabled temporarily during execution; no elevation prompt is requested.

## Audio outputs, shortcuts, and monitors

On Android, open Remote > Sound and tap the audio-output button, then choose a device in the Audio output sheet. The browser remote uses its output selector and Use output button. This changes Windows default playback and communications roles; apps pinned to a specific device may keep using it. Unplugged/disconnected outputs are rejected. The isolated Windows adapter uses the IPolicyConfig compatibility interface, which is not a documented public Windows API; Windows updates may affect switching, and failures are surfaced.

In the PC app, open Configure > Quick launch shortcuts. Enter a name, then select Choose local app or .lnk, or enter an http(s) website and select Add URL. Only locally approved entries appear on the phone. Remove an entry on the PC to reject future launches by its ID. Application arguments can be configured in a locally approved .lnk file; no remote command-line input is accepted. Shortcuts are saved in %LOCALAPPDATA%\TapMyPC\shortcuts.json. Missing applications produce an error when launched.

On Android, the Devices tab shows each display's brightness slider and power buttons. Unsupported controls are disabled with an explanation. Built-in brightness uses Windows WMI when supported; external monitors use DDC/CI, which may need enabling in the monitor's physical menu. Adapters, docks, drivers, HDR modes, and monitor firmware can affect support. All-monitors-off remains available separately.

Individual off requests use DDC power-saving mode. Some monitors stop accepting DDC commands or disappear from Windows while off and require their physical button to wake; the UI reports an unreachable display rather than claiming it can turn it on. Commands report a request, and device refresh reads back the available state.

On Android, use Settings > Refresh devices or pull to refresh after plugging/unplugging devices or editing shortcuts. Lists also refresh on connection and after commands. Output, monitor, and shortcut lists are separate from the two-second status poll; failed list reads retry on the existing ten-second foreground cadence.

## Bluetooth on/off

The phone remote has a Bluetooth card showing On, Off, Mixed, Disabled, or Unavailable, plus explicit Turn on / Turn off buttons. It controls the PC's Bluetooth radios over the existing Wi-Fi connection. Turning it off disconnects Bluetooth peripherals; confirm before sending that request. It never changes Wi-Fi or disables devices through Device Manager.

The first change may require Windows consent on the PC. Missing adapters, disabled radios, or rejected access are reported without blocking other remote controls. Status reads do not request permission. A command accepted by Windows may still be transitioning; the remote refreshes the effective state.

These controls change radio power. The separate phone-to-PC Bluetooth transport is implemented; turning off the PC radio will disconnect it. Bluetooth peripheral management remains unimplemented. See [Bluetooth setup](bluetooth.md).

## Startup and local data

Startup is off by default. The checkbox writes a per-user Run entry that launches the current executable with `--tray`. This mode respects the saved connection preference and keeps the window hidden; a paused host stays paused. Use a stable published executable path before enabling startup. Remove the checkbox before moving/deleting that executable.

Host preferences and paired-client hashes live in `%LOCALAPPDATA%\TapMyPC\host.json` and `devices.json`. The same directory contains `identity.json` with the public certificate thumbprint reference. Certificate keys are stored separately in the Windows user certificate/key stores. Do not edit these files while the app is running. Corrupt or inaccessible configuration is reported rather than silently discarded. Existing security files containing JSON null, malformed records or duplicate device IDs are rejected before authorization. Damaged files remain in place; close the app and restore a known-good backup. A missing pairing-protection file on an existing installation cannot reopen first-run enrollment. Never delete protection data to bypass an enrollment limit. These per-user files and keys are not a defense against compromise of the Windows user account.

The dashboard opens at 680 × 640 with bundled Inter typography, a frameless title bar, and minimize, maximize/restore, and hide-to-tray buttons. Sign-in startup and command notifications are on the main screen. Pair a Phone opens QR/manual setup; Activity opens command history; Configure shows Authorized phones, Connections, Remote Desktop, Quick launch shortcuts, Hardware monitoring, Appearance, and Advanced. Startup and notification preferences remain on the dashboard. Connections groups the adapter, Public network approval, firewall status, Bluetooth readiness and Tailscale access. Advanced opens the dedicated diagnostics window and connection identity details. Only one panel opens at a time; Escape, its close button, or the dimmed backdrop dismisses it. Newly generated QR invitations open the pairing panel automatically. The latest feedback appears on a smaller, wrapping line beneath the network address; pending-action cancellation remains on the main screen.

### Phone activity and PC notifications

The connection card shows a gray **No phone connected** badge while idle. When a phone is active, its name appears below a **Bluetooth**, **Wi-Fi**, or **Tailscale** badge. The badge backgrounds and outlines are blue, green, and purple respectively. The badge icon, label, and phone name use the theme text color. The card border uses the selected accent. The title-bar dot uses your theme accent and pulses while the dashboard is visible. Activity expires after ten seconds. Authenticated browser requests and phone availability checks also count. Stopping connections or revoking a client clears its presence.

Windows preference toggles use the selected theme accent when on. Android follows the same badge styling on its selected-PC card and uses a disconnected icon on the gray Offline badge.

The PC notification banner follows your desktop theme, accent, Inter font, and corner styling, with a brief fade on appearance. Failures remain red, and scheduled actions retain their countdown and Cancel action button. Notifications stay silent and do not activate or steal focus. The title-bar pulse stops while the dashboard is hidden/minimized, and notification suppression settings remain unchanged.

### Appearance and resizing

Configure > Appearance offers Dark, Light, Midnight, Forest, and Plum themes. Pick Blue, Mint, Purple, Teal, or Amber independently as the accent. The main window, tray menu, and PC notification banners update immediately. These choices are saved in `%LOCALAPPDATA%\TapMyPC\appearance.json`; network preferences and paired devices are independent. Drawer transitions, feedback fades, and the connection pulse animate independently of Windows visual effects. There is no separate animation setting, and legacy motion values are ignored. No Windows visual settings are changed.

Cards expand horizontally, up to a 1100-DIP dashboard width. At a window width of 1120 DIPs, essential preferences move beside the connection/pairing cards. Taller windows give panels and lists more usable space, while controls retain their natural height. Widgets have sharper corners; the outer frame remains rounded. The custom companion shadow is removed after the shadow-free version proved smoother to drag. This does not change Windows visual-effects settings.

The application uses explicit ClearType/Ideal text formatting and per-monitor DPI awareness. The system font configuration is not changed; assess the live rendering on your monitor at its normal scaling. The tray and executable use the bundled multi-resolution TapMyPC icon, and the tray menu uses the selected theme and accent, modestly rounded edges, and vertically centered Inter text. The font is loaded privately without installing it in Windows.

### Upgrade from PC Remote

The application is now named TapMyPC and launches as `TapMyPC.exe`. It reads legacy `%LOCALAPPDATA%\PCRemote` preferences and paired-client records if the corresponding new TapMyPC files do not exist. New writes use `%LOCALAPPDATA%\TapMyPC`. Existing browser credentials migrate to the new local-storage name on page reload, and valid legacy certificates are reused to preserve server identity.

Exit the old PC Remote instance before opening TapMyPC; both versions share an instance lock to prevent conflicting listeners and timers. If sign-in startup was already enabled, launching TapMyPC migrates that existing opt-in to its current executable path. No startup entry is created for users who had not enabled it. The new executable name/path may require updating a program-scoped firewall rule; no rule is changed automatically.

## Publish

The Windows download from GitHub contains one `TapMyPC.exe` and license documents. Extract the ZIP once. The executable requires both the .NET 10 Windows Desktop and ASP.NET Core runtimes. Keep both on the latest security patch; this validation used 10.0.15. The executable can use an older machine-wide runtime even when the development SDK is newer, so check the installed/running runtime separately. For a local folder build or a staged update, use the commands below.

```powershell
dotnet publish src/TapMyPC.Desktop -c Release -r win-x64 --self-contained false -o artifacts/publish/TapMyPC
```

Run `TapMyPC.exe` from that folder. Keep its companion files together. This is a folder deployment, not an installer, and requires both .NET 10 Windows Desktop and ASP.NET Core runtimes on the target PC.

## Update files

The update script copies the complete publish tree, including nested runtime libraries, while preserving existing installation files and per-user settings. Keep the folder structure produced by publish.

Android keeps the PC connected when status succeeds but a device list fails. The affected section shows a warning and retries its read on the existing ten-second cadence or on manual refresh. Credentials rejected by any request still require pairing.

## Apply a staged update

When the existing published app is running, build the next version separately:

```powershell
dotnet publish src/TapMyPC.Desktop -c Release -r win-x64 --self-contained false -o artifacts/publish/TapMyPC-next
```

Exit the old app using its tray menu when convenient; pending timers will be canceled. Then, from the repository directory:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\tools\Apply-Update.ps1
```

Open the usual `artifacts/publish/TapMyPC/TapMyPC.exe` afterward, then resume connections if paused and reopen the phone app/page. The script refuses to update a running copy. It copies staged files into the existing location, leaves user preferences/paired devices untouched, and preserves the executable path used by startup and program-scoped firewall rules. It does not kill the old host, change firewall settings, or run PC controls. Optional `-Launch` starts the updated executable after copying.

If you normally run TapMyPC from a versioned folder, pass that folder to `-InstallDirectory` so the update uses your existing executable path and firewall rule.

## Simulator

```powershell
dotnet run --project tools/TapMyPC.Simulator -c Release
```

The simulator binds only to `https://127.0.0.1:45832`, prints a one-time pairing code, and uses memory-only audio/state plus simulated power/media/display actions. It has no dependency on the Windows control project. Restart it for a fresh pairing code or after code expiry. Stop with Ctrl+C. Credentials/settings do not survive simulator restart.

## Remaining limitations

These are development builds. IPv6, a desktop installer, presets, a standalone remote touchpad or keyboard, display arrangement, iOS deployment, and Bluetooth peripheral management remain outside the current implementation. Keyboard and pointer input inside the Android Remote Desktop viewer are available in the preview.

Configure groups phone permissions first, followed by collapsed connection setup, Remote Desktop, shortcuts and monitoring. Advanced contains Connection diagnostics and Connection identity. Firewall status identifies setup needed or access available.


### Pairing protection in Windows 0.19.5

Initial enrollment opens automatically once per saved settings directory. After expiry or closure, use Show pairing QR locally. Five incorrect QR/manual attempts in a one-minute window close enrollment. Regenerating QR codes and restarting the host preserve the budget. After the window ends, reopening remains a local action. Paired phones remain usable during lockout. Pairing HTTP requests have a separate per-IP allowance from status traffic. See [pairing limits](api.md#pairing-protection-in-windows-0195).


### Manual enrollment and connection diagnosis

Open **Pair a Phone → Manual pairing** to copy the PC address, temporary code and certificate fingerprint. The fingerprint also remains in Advanced connection identity settings. A closed or locked invitation clears its temporary code and QR.

**Matching rule found** confirms that a recognized rule matches the listener. Successful authenticated phone traffic is reported separately. Rule checks cannot prove router reachability or fully evaluate third-party security products. A possible blocking rule may affect only some remote addresses, ports or interface types, so review its scope in Windows Firewall.

Enable verbose diagnostics on both clients, retry once, then copy the logs. Compare the UTC timestamp and request ID. PC events include the source address, listener address and HTTP status. Phone events include the destination, elapsed time and failure category. A phone attempt that fails before HTTP reaches the PC has no matching PC event. Phone timeouts alone cannot distinguish firewall, VPN, routing or isolation problems. Logs include addresses and request IDs while excluding credentials, code values and QR secrets.

When Android reports **No route to the PC**, first compare the QR address with the PC's selected adapter. Check whether the phone can reach that interface, whether Wi-Fi isolation is enabled, and whether a VPN changes app routing. Ethernet and Wi-Fi on the same PC can have different reachability.

For a fresh diagnostic attempt, select **Clear logs** on each device before retrying. Windows removes the current and rotated connection logs. Android clears its connection log. Verbose mode keeps its existing expiry. Refresh after the attempt to see new events.

Windows diagnostics opens alongside the main window. Enable verbose logging, clear both device logs, retry the connection, then refresh and copy both reports. Reopening diagnostics focuses the existing window. Hiding TapMyPC to the tray closes the diagnostics window while its logging session continues.

For Android manual pairing, enter the PC IPv4 address, such as 192.168.1.6. HTTPS is automatic and the default port is 45831. Re-pairing retains the saved PC port. Add :port for a custom port, such as 192.168.1.6:49000, or paste the full HTTPS link from the PC. The app uses the chosen port without probing other ports.


### Connection recovery verification

Use Automatic on the phone when testing fallback, and enable Tailscale on both devices if it is the intended backup. Confirm the PC's Tailscale address is saved in the phone's Connection settings after pairing or a successful status poll. A Local network only preference deliberately excludes Tailscale and Bluetooth.

With a paired phone connected through Ethernet, enable verbose logging, clear both logs and unplug Ethernet. Check the desktop's new listener and the phone's active-route badge. If Wi-Fi is unreachable, Automatic should try a learned Tailscale route. Reconnect Ethernet and verify a subsequent status recovery returns to LAN. No power or media command should be repeated by recovery. Device measurements remain necessary for sleep/resume, VPN changes and router isolation.


### Pairing on a Public network

When pairing is waiting for an identifiable Public network, Pair a Phone shows the selected network and an **Allow this Public network and pair** action. Read the local exposure and approval-lifetime notice, then select it only for a network you control. The existing network-specific session grant is used and the active network is revalidated before approval. Firewall setup remains a separate administrator-approved action. Configure → Connections still offers Public access revocation. Paused connections offer Start connections. Networks that cannot be identified remain waiting with an explanation.


A connection error may result from router or guest Wi-Fi settings that prevent devices from communicating. The app presents this as a possible cause alongside addresses, listener readiness, firewall and VPN routing. It does not infer a particular router setting from a timeout. Current compatibility checks establish tested behavior rather than guaranteed connectivity across all networks; physical failover, sleep/resume and additional network-policy cases remain in the verification matrix.

### Live connection logs

Open Windows Configure > Advanced > Connection diagnostics, or Android Settings > Advanced > Connection diagnostics. Both viewers now update every second while open. They pause the display when you scroll into history or select text, so copying and reading are stable. Return to the top and deselect text to resume. Recording continues while the display is paused. Refresh and Copy remain available, and Clear logs retains the active verbose session.

### Firewall evidence correction in Windows 0.19.14

A positive allowance result now requires an applicable rule with the matching desktop executable. The legacy COM view can expose unrelated packaged-app rules with no executable path; such entries cannot establish TapMyPC coverage and no longer suppress its setup prompt. This is deliberately conservative: generic global rules or unsupported forms may provide actual access without being counted as positive app-specific evidence. The status describes recognized rules, while real phone requests establish reachability. Potential Block rules are still reported conservatively.

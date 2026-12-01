# Mobile connections and trust

Android supports QR and manual pairing, saved PC profiles, and connections over the local network, Tailscale, and Bluetooth. See [current versions](setup.md#versions-and-qr-visibility). Wake-on-LAN can use direct local sending or an explicit [external relay](wake-settings.md); wake routing is separate from PC connection preferences. See [local wake setup](setup.md#android-wake-on-lan).

## Current Android enrollment

The PC automatically starts connections on a Windows Private/Domain network and opens an initial five-minute QR window when no phones are paired. Add another phone opens a fresh window; Show QR refreshes an expired initial invitation. The QR contains a versioned TapMyPC JSON payload with the PC name, HTTPS address, exact certificate SHA-256 fingerprint, expiration, and a random 256-bit single-use secret. It contains no permanent command credential.

The Android app scans locally, validates the payload, previews the PC, and verifies the pinned TLS certificate before sending the secret to /api/v1/pair/qr. Successful redemption returns a normal persistent per-phone credential stored through platform secure storage. No typing is needed in the QR path. Manual address/fingerprint/code entry remains available.

QR and browser/manual code enrollment share one window. Successful use of either consumes both. Regeneration, expiration, five invalid attempts, or stopping/exiting the host closes that window; the desktop hides the QR after observing closure. No HTTP endpoint generates or exposes QR invitations. Payloads/secrets are not logged.

Saved profiles distinguish pinned certificates rather than just IP addresses. Reconnection tries saved addresses and matching mDNS hints. The desktop remembers its existing certificate in identity.json and reuses it across IP changes. Renewed certificates are accepted only with a previously verified identity key and valid dates. A different key requires explicit local reset and fresh enrollment. See [mobile setup](../mobile/README.md).

## Certificate renewal and recovery

The desktop checks validity at listener startup and during its existing ten-second network checks. Within 30 days of expiry it stops/restarts only the listener and advertisement, issues a new one-year certificate with the same persisted RSA private key, and saves its new thumbprint. No certificate-store root trust, Windows clock, startup preference, or power timer changes are required. Old certificate entries are retained; they are not silently removed from the user's store.

Android initially checks the exact QR/manual SHA-256 leaf fingerprint. After a verified connection it derives SHA-256 of the DER SubjectPublicKeyInfo from the actual TLS certificate, persists it as optional keyPin in the existing protected profile, and still requires valid certificate dates. Valid renewed certificates with that key can use the existing bearer token. Renewal does not extend revoked phone access. Profiles without keyPin remain leaf-only until a successful verified connection upgrades them; a phone that never connected before renewal must re-pair. Update the phone before the desktop when a certificate is already near expiry. Older Android builds may require re-pairing after every certificate renewal.

Discovery adds pk=identity-key SHA-256 alongside the existing fp leaf fingerprint. Either saved identity can supply an address hint; TLS and bearer verification remain mandatory. Profile selection IDs remain stable across renewal. Profile writes are serialized and failed migration saves retry without replaying commands.

If the certificate/private key is missing or unusable, use desktop Configure > Advanced Network & Security > Reset connection identity. Confirm Reset and revoke all phones. The listener closes, a fresh key/certificate is created, all old credentials/invitations are persistently revoked, and connections resume only if previously enabled and the network is trusted. Pending timers continue. If paused/offline, the identity can still reset; resume connections on a trusted network to display a fresh QR.

On Android select the affected PC, then Settings > Re-pair selected PC. Explicitly scan and confirm that PC's new QR, or enter its new fingerprint and manual code. Only that profile is replaced; other PCs remain saved. No changed identity is accepted merely because its name/address matches. Browser users must verify the new fingerprint and accept the new self-signed certificate after renewal/reset.

## Browser pairing and desktop startup

The browser uses a manual HTTPS address and a single-use six-digit pairing code. Pairing creates a persistent per-client bearer credential; the PC stores its hash and supports revocation. Reconnects do not inherently require another code. Browser credentials are origin-bound, so an address change affects access to saved browser storage.

Normal desktop launch resumes connections unless Stop connections was previously selected. A network change restarts the listener on the selected trusted adapter; Public networks require explicit session approval and unidentified networks remain paused. The Windows app offers a firewall consent popup and a Configure action for the current listener. Both clients keep bounded local connection logs separate from Activities. Open Advanced → Connection diagnostics on Windows or Android. Android also provides it on the Add PC screen.

## Automatic connection behavior

- Android discovers _tapmypc._tcp services with native NSD while foregrounded, and tries saved addresses. Advertisements contain a version, public certificate and identity-key fingerprints, and machine name, never a credential.
- Treat discovered names, IDs, and addresses as untrusted hints. Verify saved cryptographic identity before sending credentials or commands.
- Authenticate silently per PC; ordinary restarts, IP changes, and temporary disconnections do not require new enrollment.
- Existing valid certificates migrate into a persistent identity reference. The desktop renews within 30 days of expiry, including after expiry when the original private key still exists. A missing/unusable key, or a lost identity reference with existing paired clients, fails closed with a local reset instruction. Older installations that have saved phones but never wrote identity.json require a local reset instead of guessing a certificate from its subject. Never silently trust a replacement key.
- Start/Stop connections is remembered independently of Windows sign-in startup. Normal exit preserves that preference. No trusted network means waiting, with checks on network change and every ten seconds.
- Show selected-PC connection feedback plus per-PC Connected, Available, Offline/searching, or Pairing required. Foreground reads retry automatically; saved selection persists. Revoked credentials require another QR.
- A successful pinned/authenticated status response establishes the selected-PC connection. Failed audio-output, monitor, or shortcut lists show a warning in the affected section and clear that list, without marking the PC offline. Failed device lists retry on the existing ten-second foreground cadence or on manual refresh. Failed status or rejected credentials still disable control; 401 requires pairing.
- Do not replay non-idempotent media, launch, or power-scheduling commands during reconnection.

Android protects credentials with Keystore-backed encryption. Credential loss, PC-side revocation, or identity reset requires recovery or pairing.

## Multiple PCs

The Android client supports separately selected saved profiles for multiple PCs. The saved certificate fingerprint is the current stable identity; the Android profile also stores a verified identity-key pin that survives normal renewal. Explicit recovery changes the key and re-pairs only the deliberately selected phone profile. Pair each separately. Each profile owns its PC identity, friendly name, endpoint hints, trust pin, and credential. Each PC retains independent paired phones, capabilities, shortcuts, activity, and timers.

Keep selected PC visible, especially in power confirmations. Switching profiles must isolate responses and in-flight work. Never redirect commands or silently fall back to another PC. Hardware monitoring availability depends on the collector running on the selected PC. The desktop connection badge reflects authenticated requests in the last ten seconds, including requests whose operation later fails; it does not establish that all hardware queries succeeded. See [connection feedback](action-feedback.md#main-window-connection-indicator).

## Security and validation

This is a development implementation, not a production security audit. Persistent pairing is compatible with secure operation when credentials are protected, PC identity is verified on every connection, and credentials remain revocable.

Test wrong-key rejection before credential transmission, QR expiry/reuse, rate limits, revocation, protected storage, per-PC isolation, IP changes, identity renewal/replacement, and reconnection without command replay. Discovery never grants authority. Preserve input validation and power confirmations.

## Reachability and alternatives

Saved pairing cannot make blocked traffic pass. A connection timeout alone does not prove isolation.

| Situation | Expected behavior |
| --- | --- |
| Reachable trusted LAN, PC wired or wireless | Existing IP API can work with correct host/firewall setup |
| Discovery blocked but direct traffic allowed | Last-known/manual address may work; verify identity |
| AP/client isolation blocks peer traffic | QR, saved pairing, and a known IP cannot restore direct control |
| Different networks or mobile data | Use [Tailscale](tailscale.md) while the paired PC is awake and running TapMyPC |
| Personal hotspot/private router | Candidate alternate LAN; test phone-to-client traffic, discovery, and firewall profile |
| USB networking/tethering | Future candidate; support and addressing require device/platform tests |

Ethernet does not guarantee an isolated Wi-Fi phone can reach a wired PC. A VPN is not automatically a workaround: direct peer traffic may still be blocked; internet-based relaying/routing may be required.

Do not bypass managed-network policy, disable firewall protections, or expose/forward the command port publicly. Public-network hosting is not enabled automatically. Bluetooth secondary transport is implemented separately from Bluetooth radio on/off. After initial Wi-Fi enrollment and verified Bluetooth metadata, a saved phone can use Bluetooth without LAN reachability. USB, Wi-Fi Direct, and internet relay remain unimplemented. See [Bluetooth](bluetooth.md).

## References

- [Android discovery](https://developer.android.com/develop/connectivity/wifi/use-nsd)
- [Android Keystore](https://developer.android.com/privacy-and-security/keystore)
- [Apple Keychain](https://developer.apple.com/documentation/security/adding-a-password-to-the-keychain)
- [OWASP mobile network security](https://mas.owasp.org/MASVS/08-MASVS-NETWORK/)
- [Cisco Meraki isolation](https://documentation.meraki.com/Wireless/Operate_and_Maintain/How_Tos/Firewall_and_Traffic_Shaping/Wireless_Client_Isolation)

## Separate routes and Tailscale

Saved profiles have independent localAddress and tailscaleAddress slots alongside the active address and Bluetooth metadata. Automatic tries local candidates, Tailscale, then Bluetooth; the three Only modes never cross routes. Authenticated status supplies optional networkConnection hints, which are validated as local/Tailscale numeric HTTPS addresses before saving. Each candidate still requires pinned TLS identity before credentials. On a preferred-route recovery probe, an active Bluetooth stream is reused rather than opening a second RFCOMM session. Commands never replay.

Settings > Connection shows the active route, all four preferences and separate Local network address / Tailscale address entries. The editor accepts a bare IP and preserves the known port; Expanding Advanced reveals the port field, and Back returns to Connection. Exact-endpoint verification precedes saving and preserves the selected preference and other endpoint. Choosing Tailscale only without an address opens setup and selects that preference after successful verification. Bluetooth stays available independently of Wi-Fi/Tailscale and only requires permission when actually used.

Legacy wifi profiles migrate to local or tailscale based on the saved IP; identity and credentials are retained. Missing slots can be learned on the next verified connection. See [Tailscale setup](tailscale.md) for listener behavior, compatibility and firewall scope.

### Pairing protection in Windows 0.19.5

The PC opens its initial pairing invitation automatically once per settings directory when there are no saved phones. Expiry, lockout, listener refresh, Stop/Start and application restart do not restore automatic enrollment. Use Show pairing QR on the PC to reopen locally. Existing settings without pairing protection metadata get this initial behavior once after upgrading.

Five incorrect QR/manual attempts within one minute share a PC-wide budget across invitations, routes and application restarts. The fifth failure closes enrollment. Local reopening is allowed after the attempt window ends and remains explicit. The first failure starts the minute window. Saved phones and ordinary authenticated commands remain usable during lockout. The PC persists attempt metadata without pairing secrets in pairing-protection.json.

Each HTTPS listener additionally allows ten pairing requests per source IP per minute, shared by QR and manual endpoints. Pairing requests use a separate HTTP allowance from ordinary API traffic. An HTTP limit response is 429 with an error message. A closed pairing window still rejects enrollment with 401. These limits can reduce enrollment disruption but cannot prevent an on-network caller from exhausting an open invitation's attempt budget.


## Recovery in Windows 0.19.9 and Android 0.19.8

The desktop prefers an eligible ordinary wired adapter over Wi-Fi when both have gateways. Known virtual/VPN driver descriptions and Tunnel/PPP interfaces rank last. Users can still explicitly select a trusted adapter. If that address disappears, the listener falls back to an eligible route. Public network approval and separate Tailscale opt-in still apply. Resume requests a listener check even when Bluetooth transport is disabled.

Pairing responses now optionally include the active networkConnection hints. A pinned, successfully enrolled phone saves them before its first status poll, including the available Tailscale listener. Successful status recovery also learns hints before publishing the recovered profile. Older hosts without this field continue to work. Hints describe active listeners, so clients do not treat every installed adapter as a working API endpoint.

Recent identity-matched discovery hints are tried before the saved local address. Rediscovery promotes a hint, up to four are cached per saved PC, and unverified hints expire after five minutes. A recovery pass uses up to two fresh local hints plus the saved local slot, followed by the saved Tailscale slot and then Bluetooth in Automatic mode. TLS verifies the saved PC identity before credentials are sent to a hinted address.

Each local status attempt is capped at four seconds, Tailscale at eight seconds and Bluetooth at 25 seconds. With all three local candidates and both fallback transports configured, one recovery pass has at most 45 seconds of configured request wait budgets. Active-status failure detection and polling/scheduling add time outside that pass. A common saved-LAN-to-Tailscale recovery uses at most four seconds for the failed LAN probe followed by the Tailscale attempt. These are client timeout budgets, not measured recovery guarantees for every device.

A healthy active Tailscale or Bluetooth connection is reused while checking higher-priority routes for the same identity and token. Concurrent polling refreshes are ignored. Stale results from a different selected PC are discarded. Recovery performs status reads and never replays commands. Revoked credentials stop recovery. The UI reports checking saved routes and directs failures to Connection settings and diagnostics.

The known local Wi-Fi reachability problem still requires router/network investigation. Neither discovery nor an address hint can make an isolated interface reachable.

## Adapter-switch recovery in Windows 0.19.12 and Android 0.19.10

Automatic desktop selection supplies up to three eligible physical LAN candidates through verified status/enrollment. Android keeps them in protected profile storage alongside the last working endpoint, so a previously learned Wi-Fi address can recover after Ethernet disappears even when discovery is unavailable. These future candidates are not additional active listeners. Public approval, manual selection, TLS identity verification and connection-mode boundaries remain enforced. Invalid, non-private and excessive optional candidates are discarded. A verified empty list removes previous alternatives.

Recovery now tries up to four local destinations total, preserving the saved primary slot after up to two fresh discovery hints, followed by authenticated alternatives and the optional Tailscale route. Local status waits are capped at four seconds, Tailscale at eight seconds and Bluetooth at 25 seconds, including active-connection status failure detection. A recovery pass with all routes has up to 49 seconds of configured waits, plus initial failure detection, host reconciliation and polling/scheduling time. Most two-adapter transitions use fewer destinations. These are request limits, not a guarantee of a fixed wall-clock recovery time.

During foreground offline retries, Android refreshes native discovery every ten seconds. Desktop advertisements use endpoint-specific service names after a rebind. Previously paired profiles learn alternatives on their next verified connection; no new enrollment is required. If every saved destination is stale and discovery is blocked, edit and verify the PC's current address in Connection settings. Router isolation still requires an allowed route.

Both diagnostics viewers update every second while open. Display updates pause while scrolling through older events or selecting text and resume at the top with no selection. Recording continues during this pause. Verbose remains an independent 15-minute option.

On November 29, the owner unplugged and reconnected Ethernet with home Wi-Fi active. The updated production phone automatically showed PC · Wi-Fi, then PC · Ethernet; PC socket inspection confirmed the corresponding listener/phone connections. No address editing, QR or code was used. Checks were observed after the requested approximately 15-second waits, not measured with a synchronized stopwatch. Sleep/resume, DHCP-only changes and wider VPN/router coverage remain device-matrix work.

## Responsive fallback checks (Android 0.19.11)

Automatic keeps polling a working Tailscale or Bluetooth client while one separate status-only probe checks a preferred network route. Probes rotate through the bounded eligible candidate list on the ten-second retry cadence; local probes wait at most four seconds and Tailscale probes eight seconds. A verified candidate is adopted at a safe polling boundary, with the old connection retained while a command is busy. Failed preference checks do not mark the healthy fallback offline. Disconnect/profile replacement closes candidates and discards late results. A verified 401 still requires re-pairing, and commands are not replayed. This changes preferred-route checks while connected; initial connection or recovery after actual transport loss still follows the configured route order and wait budgets.

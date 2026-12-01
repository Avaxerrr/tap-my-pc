# Wake relay integration

For current step-by-step instructions, use the [Wake PC setup guide](wake-settings.md). This page also retains adapter design details and version history.

Android 0.20.0 implements configurable wake relays with an initial RecoveryGateway-compatible adapter. The generic hardware-independent wire contract remains a draft; no universal relay API is claimed. The tested firmware baseline is RecoveryGateway 3.1.3. Other APIs require a supported adapter.

## Wake-device labels — Android 0.23.1

The user interface calls the sender a **wake device**. **Wake device name**,
**Compatibility type**, **Test wake device** and related import/removal/help labels
use that term. Compatibility choices are **TMP-compatible device** and
**RecoveryGateway**; both existing implementations remain available.

TMP-compatible fields are **Home-network address** and **Remote address**.
Both still require HTTPS numeric IPv4 origins. Tailscale is an example remote
route, not a requirement of that protocol. The RecoveryGateway adapter keeps a
**Tailscale address** field because its existing IPv4-range/VPN checks remain.
This release neither adds nor verifies Cloudflare, ZeroTier, NetBird or other
network services. Internal relay identifiers, protocol, storage, trust and
credential formats are unchanged. Earlier screen labels below are historical.

## Unified Wake PC settings — Android 0.23.0

Open **Settings > Wake PC** for both direct and relay wake. The editor shows a
shared PC adapter MAC, an explicit sender selection, and the selected method's
settings. Direct wake has expandable broadcast IPv4/UDP port fields. Relay wake
retains QR/file import, TMP-compatible/RecoveryGateway options, manual details,
connection testing, shared relay credentials and per-PC binding.

Opening the editor does not migrate or save existing settings. The initial MAC
comes from the active relay binding, or the effective local adapter for direct
wake. Saving applies that displayed adapter to local settings and the PC's saved
relay binding; existing differing MACs become shared only on explicit Save.
Local broadcast/port settings and relay credentials are retained across method
changes. Direct wake needs no connection test; relay save still requires one.
Local reset/removal is a draft until Save; Back cancels it. No change to protocol,
authentication, certificate trust or one-request wake dispatch, and no automatic
route fallback. Earlier screen-name references below describe older versions.

## Compact setup — Android 0.22.3

Both relay options remain available for new and saved profiles:
**TMP-compatible relay** uses the existing draft wake-only HTTPS protocol;
**RecoveryGateway** uses the existing dashboard administrator authentication.
These are display labels only; protocol identifiers, enrollment formats and
saved credentials are unchanged. The draft status and fixed type of saved
profiles are explained in Help.

The form keeps brief import, adapter and test/save hints. Saved secure access
shows a credential summary; **Advanced details** opens the shared relay's
addresses and credential. **Home-network HTTPS address** and **Remote HTTPS
address** refer to the relay; provide either or both. A remote Tailscale address
requires Tailscale on the phone. No automatic request or wake is sent by opening
Help or importing access.

**Setup & compatibility guides** opens the existing TMP repository using the
same external-link action as About. This is an explicit repository destination
until dedicated user setup and relay implementation guides are published; it
does not link to an assumed future documentation path. Help labels that temporary
destination. Link failures show feedback without saving or changing credentials.

## Setup clarity — Android 0.22.2

The editor uses three sections: import/saved wake access, the selected PC's
adapter, and test/save. QR/file import is the primary secure setup path.
**Advanced: addresses & credential** opens manual settings; saved secure relays
initially show an address summary with secret fields collapsed. Home-network
and Tailscale HTTPS addresses both belong to the relay. Either or both may be
supplied, but at least one is required. Home-only use needs no Tailscale.

The import review identifies the supplied name as the relay's phone/app access
label. One credential may permit several PCs, but each TMP PC profile selects
its own adapter. A saved profile displays its fixed protocol with an explanation
instead of a disabled protocol dropdown. Add a new relay for a different protocol.
Existing secure/legacy profiles, storage, permissions, explicit testing and wake
routing are unchanged. Removing a relay from TMP does not revoke it on the relay.

## Secure relay option — Android 0.21.0

The app adds an experimental adapter for [wake-relay revision 1-draft.1](wake-relay-protocol.md). It uses HTTPS, an explicitly enrolled SPKI key pin, certificate validity checks and a dedicated wake-only token. The stock adapter below remains available without migrating its password or trust automatically. Stock RecoveryGateway does not implement the secure interface.

1. Obtain a client credential through the relay's trusted provisioning process. Grant only the intended physical adapter MACs. Keep its token private; the app never needs the dashboard password for this option.
2. Select the PC, open **Settings > Wake relay > Add a relay**, and choose **TMP-compatible relay**.
3. Enter a name and at least one HTTPS IPv4 origin: **Home-network HTTPS address** and/or **Tailscale HTTPS address**. Include the service's port, for example `https://192.168.1.20:9443`. DNS names, URL credentials, paths, query strings and fragments are not supported by this initial transport. A generic remote IPv4 service is allowed; it is not restricted to Tailscale.
4. Paste **Wake credential JSON** from trusted provisioning. Required fields are `relay_id`, `spki_sha256` (64 lowercase hex characters) and `token` (32–128 ASCII token characters). Do not paste a relay private key. The existing experimental enrollment envelope `wake-relay-enrollment-1-experimental`, revision `1-draft.1`, can also carry those fields; optional certificate, client ID and MAC metadata are not required by the wire protocol. This is manual import, not QR enrollment or automatic trust discovery.
5. Enter the MAC of the target PC's wake-capable physical adapter; an existing verified local wake MAC is prefilled where available. Use the adapter proven to wake that PC, whether Ethernet or supported Wi-Fi. Select **Test relay connection**, then **Save**. The non-waking test checks identity, protocol and token, not target permission. A relay with only info/wake works without a dashboard or target-list API; permission is enforced by the relay when waking.

Each wake snapshots its configuration and checks the awake relay's local address first, using connected Wi-Fi rather than requiring Tailscale. With a VPN active, normal Android routing is used only when its route table leaves that local destination outside the tunnel; without a VPN the socket binds to Wi-Fi. If that candidate is unreachable or fails enrolled identity verification, it may check the configured remote address. Tailnet remote addresses require an active VPN route; other remote endpoints use the available configured network. A verified authorization rejection, malformed response or incompatible protocol stops the action. No sleeping-PC response is required for address selection.

After one endpoint passes, exactly one wake POST is attempted there. No other endpoint, direct local packet, redirect or automatic retry follows that attempt, even if the response is lost. Candidate checks have four-second exchange budgets and wake has six seconds; two candidates plus send have about fourteen seconds of transport budget. Packet submission never marks the PC online; existing separately pinned PC status recovery does that.

**Direct local Wi-Fi** is an explicit per-PC override and retains an existing relay association/credential for later. Selecting the saved relay enables it again. A missing relay remains an error unless the owner explicitly chooses direct local sending. Removing the stored credential does not revoke it on the relay.

Only the explicit SPKI enrollment trust profile is implemented here; platform-PKI and DNS endpoint profiles, optional target listing, QR import, automatic renewal/key rotation management and stable interoperability certification are pending. The compatible prototype now supports physically authorized USB same-key renewal, with an explicit relay restart to apply it. Existing app pin/token enrollment remains valid; this is a manual maintenance procedure, not automatic renewal or unattended lifecycle management. Provisioning/administration remain relay responsibilities, outside the app.

## Guided enrollment — Android 0.22.0

For a compatible relay that exports enrollment, choose **Add a relay > Secure wake relay (experimental)**, then **Scan enrollment QR** or **Import enrollment file**. Scan directly from the trusted relay, or select its UTF-8 JSON file using Android's document picker. Enrollment is limited to 8 KiB. Review the relay name, local/remote addresses and target MAC, then choose **Use enrollment**. Importing neither contacts the relay nor stores credentials. Android 0.22.1 locks editor controls while a file or QR enrollment is loading so a pending import cannot be applied to a different relay selection. Cancellation or failure restores editing without saving. A separate **Test relay connection** must succeed before **Save** stores the profile and associates it with the selected PC.

If the enrollment does not include the PC's known adapter, TMP requires an explicit target selection and shows a warning. MAC metadata is only a hint; the relay enforces actual permission on every wake. Older USB enrollment files without addresses remain supported: enter at least one address afterward. **Advanced: enter or edit details manually** retains manual setup and editing. Existing saved relays retain their credentials and bindings. The help button explains protocols, addresses, revocation and power-state limitations.

The optional enrollment envelope uses the existing format/revision and adds `name`, `local_endpoint`, `remote_endpoint` and `macs` hints. Compatible relays may implement export through a dashboard, CLI or another trusted provisioning process. No dashboard API or physical-button behavior is required by the core wake protocol. Another relay's arbitrary QR or API is not automatically compatible.

The experimental reference board firmware 3.1.3-secure-wake.5 provides administrator sign-in, BOOT-authorized issuance, QR/file export, grant listing and administrator-only revocation without BOOT. It is linked from the original HTTP dashboard but never returns the new credential over that HTTP page. These controls were checked on the reference board; an Android upgrade alone does not add them to older relay firmware. Certificate status and manual renewal guidance are included; automatic or dashboard certificate renewal is not implemented.

## Understanding the secure setup fields

The two protocol choices support different relay APIs. **RecoveryGateway 3.x (legacy)** uses the existing administrator-session API. **Secure wake relay (experimental)** uses the custom draft HTTPS API and a separate wake-only token. The secure protocol is independent of hardware, but another device must implement that API or use a supported adapter; an arbitrary wake server is not automatically compatible. The protocol selector is locked for an existing saved relay to prevent changing its authentication type in place. This does not disable the relay.

Both HTTPS address fields identify the relay, not the sleeping PC. The local address reaches its home-network interface; the remote address can be the same relay's Tailscale address. Each field is optional individually, but at least one is required. Saving both allows local-first endpoint selection before one wake submission. Numeric addresses may change; identity verification still uses the enrolled key pin.

The credential JSON bundles three required values: a secret `token`, the expected `relay_id`, and the public-key fingerprint `spki_sha256`. JSON is an enrollment container, not a security mechanism or an industry-wide enrollment standard. Treat the entire file as secret because it includes the token. Public certificate and target metadata may accompany it; the relay's private key must never be imported into the phone. The board enforces the credential's allowed target MACs independently of editable app fields.

Credential issuance and revocation belong to the relay implementation. The experimental reference board supports HTTPS administrator management as described above and retains its physical USB enrollment path. The wake credential allows authenticated service information and authorized wake requests, not dashboard settings changes. Removing a credential from TMP does not revoke it on the relay.

Android 0.22.0 implements reviewed QR/file import and setup help. Board dashboard management is a separate firmware capability; no dashboard-management permission is added to wake tokens. Manual enrollment and the existing draft wake API remain compatible.

## Legacy RecoveryGateway setup

1. Enroll the relay and phone in the same accessible Tailscale network using their normal setup tools. Leave subnet and exit-node advertisement off for a wake-only relay.
2. In the relay's own dashboard, add the target PC to its Wake-on-LAN address book with its wake-capable physical adapter MAC. The relay must be on the PC's LAN; PC wake support is a separate hardware prerequisite.
3. Select the saved PC in TapMyPC, then open **Settings > Wake relay**. Choose **Add a relay** or an existing saved relay.
4. Enter a relay name, its numeric Tailscale IPv4 address (optionally with a port), and its separate administrator password. The initial adapter accepts HTTP addresses in `100.64.0.0/10`, for example `http://100.80.90.100:80`; it does not accept DNS names, LAN/public addresses, HTTPS, paths, query strings, or URL credentials.
5. Connect Tailscale and select **Test connection and load targets**. This authenticates and reads the address book without waking a PC. Select the correct saved target, then **Save**.
6. While that PC is offline, **Power > Wake PC** uses its saved relay. Existing launcher shortcuts and widgets use the same selected wake route.

Choose **Direct local Wi-Fi** and save to return that PC to existing local sending, configured separately under **Settings > Wake-on-LAN**. Wake routing is explicit and independent of Automatic/Local/Tailscale/Bluetooth PC connection preferences. There is no automatic local/relay fallback or command replay. A successful relay response shows **Wake packet sent. Waiting for PC**; the existing pinned status connection confirms when the actual PC is online.

Relay credentials are shared by reference across PC profiles. Editing a saved relay updates its endpoint/password for every profile using it. **Remove saved relay** removes its stored credential; profiles still referencing it fail with a configuration error until deliberately reconfigured. It does not revoke that credential on the relay itself. Save errors do not silently select another wake path.

Validation covers automated protocol/storage/UI checks, a physical Android-to-board Tailscale test using a fictional saved MAC, and owner-confirmed relay wake from Sleep on an Ethernet-connected laptop followed by app reconnection. A direct local Hibernate wake attempt failed on that laptop. Separate secure-adapter home-desktop results are recorded below; power-state support must be checked per target. Physical developer tests require the isolated package runner described in the [mobile README](../mobile/README.md#relay-device-test).

## Purpose

A wake relay is an independently powered device on the target PC's LAN. Android sends it an authenticated request; the relay sends a local magic packet. After the PC resumes, Android connects directly to that PC using its existing saved HTTPS identity and credentials.

The relay can be a microcontroller, router, Linux computer, or another suitable host. TapMyPC depends on a supported protocol, not the relay's hardware, dashboard, firmware language, or monitoring features. The PC remains connected to its normal router; it need not join a relay-hosted access point.

Tailscale can provide a private route from the phone to the relay's own address. Subnet routing and exit-node advertisement are unnecessary for this flow. The relay's Tailscale endpoint and the sleeping PC's endpoint are separate configuration values. The relay already knows the physical adapter MAC; it does not discover a sleeping PC through a Tailscale IP lookup.

## Compatibility policy

This document is intended to become TapMyPC's compatibility and configuration guide. It is a project-level contract, not an industry-wide Wake-on-LAN relay API standard. The network magic packet is separate from the authenticated request protocol used to ask a relay to send it.

Two integration paths define the compatibility policy:

1. A documented, versioned relay request contract that independently implemented relays can follow. Its exact wire format, authentication, trust establishment, and endpoints must be finalized and tested before publication as stable.
2. Small explicit client adapters for selected existing relay APIs. The initial adapter supports RecoveryGateway's saved-MAC API and administrator-session authentication. Supporting one vendor API does not make every other API compatible.

Entering an arbitrary URL is not sufficient. A user's device must implement a supported protocol/version or have a supported adapter. Do not present an unimplemented protocol as a selectable working option. Start with one verified adapter and a small client boundary; no plugin framework or arbitrary request/script editor is planned.

## Configuration model

| Setting | Purpose |
| --- | --- |
| Relay name | Identify an independently configured relay that may serve several PCs |
| Protocol/type | Choose a supported request/authentication implementation and compatible version |
| Endpoint | Scheme, numeric tailnet IPv4, and port for the initial adapter, independently of the PC endpoint |
| Authorization | A separate relay credential stored in Android secure storage; prefer revocable wake-only credentials |
| Server trust | The initial HTTP adapter depends on the user-configured Tailscale VPN; the secure adapter separately verifies its enrolled TLS key |
| PC association | Link the selected saved PC profile to this relay and a target MAC or stable target identifier |
| Wake path | Explicit per-PC choice of direct local sending or a saved relay, independently of PC connection preferences |

Credentials belong to the relay configuration rather than being copied into every PC association. PC pairing credentials never go to the relay. Deleting/editing associations must not silently retarget another saved PC. Removing a relay must leave its dependent profiles with an explicit unconfigured relay state.

Use stable saved target identifiers or MACs instead of mutable address-book positions. MACs identify wake adapters, not trusted HTTPS PC identity; keep those concepts separate. A normal configuration test verifies reachability/authentication and, where supported, target membership without sending a wake request.

## Required behavior for supported implementations

- Authenticate wake requests and validate the target. Reject unsupported targets without sending a packet.
- Keep the relay's local network interface and broadcast handling on the relay. Any supported explicit destination override requires validation; Android must not become an arbitrary network-command executor.
- Bound requests, response sizes, and waits. Do not automatically follow redirects carrying relay credentials to another endpoint.
- Report explicit rejection separately from uncertain delivery and successful packet submission.
- One user tap starts one operation. An ambiguous timeout must not trigger command replay or a send through a second route. A documented bounded packet burst inside that operation is acceptable.
- A successful send means packet submission, not proof that the PC resumed. Generic ping or an open port is not authenticated TapMyPC readiness.
- Android independently verifies the selected PC's status with its existing pinned HTTPS authentication before marking it online or enabling PC commands.
- Firmware logging, notifications, telemetry uploads, and cloud outages must not block the local wake handler. No cloud storage service is required by this integration.

App feedback distinguishes contacting the relay, authorization rejected, target/API not found, packet sent/waiting for PC, and uncertain delivery. The PC stays offline until its existing authenticated status connection succeeds. Show the actual PC connection route after recovery, such as Tailscale; that does not imply the PC has no other active listeners.

Preserve existing direct local wake. A phone being on Wi-Fi or seeing a familiar private subnet is not sufficient proof that it is on the target's home LAN. Select the intended wake path before submitting a request; do not infer success from relay availability.

## Transport and authorization decisions

Prefer a wake-only permission and authenticated encrypted transport for the stable contract. Require normal server verification or explicit identity enrollment for HTTPS; never disable the existing PC certificate checks to support a relay.

The initial adapter uses HTTP only inside an active Android VPN route to a numeric tailnet IPv4. Each native request validates the endpoint and supported API operation, requires an active VPN route, and binds the socket to that network. It performs no DNS lookup, proxy use, redirect following, ordinary-LAN fallback, or automatic request retry. Android checks the VPN route, not the VPN provider's identity: users must connect their trusted Tailscale client and permit TapMyPC in any per-app VPN rules. Password challenge-response alone does not encrypt HTTP cookies, requests, or responses.

Each exchange has bounded headers, a maximum 16 KiB response body, and connect/read deadlines. Only the verified Content-Length JSON framing is supported; unsupported transfer/content encodings fail closed. Password derivation runs off the Flutter UI thread with bounded challenge parameters. Session cookies are kept in memory and logged out after each operation. Administrator passwords stay in Android secure storage separately from PC pairing credentials; they are not embedded in launcher/widget metadata.

Tailscale account enrollment remains outside TapMyPC initially. Users enroll the relay and connect their phone using the existing Tailscale tools. No Tailscale enrollment keys are required in the mobile relay configuration. A relay's own credential is distinct from its Tailscale enrollment key.

## Implemented adapter: RecoveryGateway

Source and personal-device API evaluation covered stock RecoveryGateway 3.1.3. Its existing protocol is implemented as a client adapter, not the proposed generic wire contract. Compatibility with other firmware versions requires matching these semantics and verification; the 3.x label does not guarantee every future release.

| Operation | Existing endpoint and semantics |
| --- | --- |
| Authenticate | `/api/auth/challenge` and `/api/auth/login`: PBKDF2/HMAC challenge proof followed by a session cookie |
| Read targets | `GET /api/wol`: saved devices with MAC, name, destination, and port |
| Send wake | `POST /api/wol/send` with exactly one saved MAC or index; prefer MAC for stable association |
| Result | `ok`, `magic_packet_sent`, and `device_state: "not_verified"` distinguish submission from device recovery |

One accepted request sends three magic packets as a bounded firmware burst. The MAC must already exist in its saved target list. Configuring that list remains a relay administration task; the mobile wake action should not replace the address book.

Stock authentication grants an administrator session rather than wake-only permission, and the embedded web interface uses HTTP. The editor discloses this permission and transport choice. Wake-only authorization requires the separate secure adapter and compatible firmware; changing an admin password alone does not reduce its permissions. This protocol can run on any compatible implementation; it does not require ESP32-specific logic in the mobile UI.

Upstream references: [RecoveryGateway 3.1.3 API source](https://github.com/Mattboxx/RecoveryGateway/blob/v3.1.3/main/web_ui.c), [packet sender](https://github.com/Mattboxx/RecoveryGateway/blob/v3.1.3/main/wol.c), [Tailscale wake-helper explanation](https://tailscale.com/blog/wake-on-lan-tailscale-upsnap).

## Implementation and documentation milestones

1. Finalize the initial adapter and transport/authentication decisions, including any intentionally limited test mode.
2. Implement relay configuration, secure credentials, per-PC mapping, non-waking connection tests, feedback, and recovery. Document exact supported versions and configuration steps alongside delivery.
3. Verify with a fake target and packet receiver before using a real PC. Test unauthorized requests, wrong targets, unavailable relays, uncertain replies, and retained settings independently of physical wake support.
4. Verify actual wake from supported power states on a target LAN and recovery over cellular. Environment-specific physical tests may remain deferred while development proceeds; report their absence explicitly.
5. Publish a stable wire specification and compatibility checklist only after implementation and interoperability tests. Version incompatible changes and document migration separately from app versions.

Firmware setup, board GPIOs, dashboard design, monitoring, and device releases belong to the independent relay project. This app guide must remain usable after that project's temporary directory is moved out of the TapMyPC checkout.


## Secure adapter physical Sleep-wake evidence - November 30, 2026

After the separate pinned-HTTPS fictional-target tests, the owner enrolled a credential restricted to the Ethernet MAC of a wake-capable laptop through the installed Android 0.21.0 settings UI. The owner confirmed actual Sleep wake and subsequent TMP reconnection in both cases: same Wi-Fi with Tailscale disabled, and phone Wi-Fi disabled/mobile data with Tailscale enabled. This establishes owner-confirmed local and remote end-to-end behavior for the experimental adapter; no exact wake latency, independent packet capture or Windows wake-source attribution was obtained. Firmware remained enabled for that setup. The laptop result does not establish Hibernate or shutdown support; separate later home-desktop results follow below. Manual same-key certificate renewal was subsequently verified with the existing phone enrollment; automatic renewal and key rotation remain pending.


## Secure adapter home-desktop evidence — December 1, 2026

A separate wake-only credential was restricted to the home desktop's owner-confirmed Wi-Fi adapter. Android 0.21.0 saved that credential in a separate secure-relay profile, with local and Tailscale endpoints, and explicitly associated the desktop with it. A non-waking local connection test passed. The older desktop host, version 0.16.9 build 37, provided the wake metadata; no desktop upgrade was performed for these checks.

Following the local Wi-Fi/Tailscale-off and cellular/Tailscale-on Sleep-test instructions, the owner reported that the desktop woke in both scenarios. The owner additionally reported successful Hibernate wake and unsuccessful shutdown wake in the current configuration. The Hibernate and shutdown reports did not specify the phone route. These are owner-confirmed physical results, without independent packet capture, bearer-network verification, wake-source attribution or exact timing. Explicit TMP reconnection confirmation was not supplied for these desktop results. The earlier laptop Hibernate failure is a separate hardware/configuration result.

Use Sleep or Hibernate for this tested desktop configuration. Successful wake does not establish unattended relay reliability, automatic certificate renewal, or interoperability with other relay implementations. No firmware change was needed for this home setup and verification.


## Guided enrollment hardware evidence — December 1, 2026

After a fresh full-flash backup and matching-application rollback check, only the reference board application was updated to 3.1.3-secure-wake.5. Device write-hash acknowledgement and running version were checked. Existing network settings, target address book, Tailscale identity, relay identity/key pin and all three pre-existing grants were preserved. Existing phone enrollment passed its local non-waking check without re-pairing.

The actual HTTPS dashboard accepted administrator challenge-response sign-in and rejected wake tokens and a real legacy HTTP session cookie as management authentication. Anonymous access, foreign Origin, invalid MACs and issuance without BOOT were rejected. With owner BOOT confirmation, one separate fictional-target grant was created through the actual browser UI. Its displayed QR independently decoded to the same exported enrollment, and Android's system document picker imported the file into the normal app review. TMP warned that the fictional MAC did not match the selected PC; the review was cancelled without saving or changing the production binding. The test credential was then revoked through the actual dashboard with BOOT released; it returned HTTP 401 while every original credential remained accepted. The temporary phone file was removed.

No real wake or PC power commands were sent for this management validation. These checks do not establish renewed power-cycle/revocation persistence, remote management paths, comprehensive concurrent-client testing or long unattended reliability. Certificate renewal remains manual.


Subsequently, the owner confirmed successful phone-camera QR scanning and saving the newly issued credential in TMP. This is owner-confirmed enrollment/save rather than independently captured camera logs or a fresh physical wake test using that replacement credential.

# Wake relay integration

Android 0.20.0 implements configurable wake relays with an initial RecoveryGateway-compatible adapter. The generic hardware-independent wire contract remains a draft; no universal relay API is claimed. The tested firmware baseline is RecoveryGateway 3.1.3. Other APIs require a supported adapter.

## Configure Android

1. Enroll the relay and phone in the same accessible Tailscale network using their normal setup tools. Leave subnet and exit-node advertisement off for a wake-only relay.
2. In the relay's own dashboard, add the target PC to its Wake-on-LAN address book with its wake-capable physical adapter MAC. The relay must be on the PC's LAN; PC wake support is a separate hardware prerequisite.
3. Select the saved PC in TapMyPC, then open **Settings > Wake relay**. Choose **Add a relay** or an existing saved relay.
4. Enter a relay name, its numeric Tailscale IPv4 address (optionally with a port), and its separate administrator password. The initial adapter accepts HTTP addresses in `100.64.0.0/10`, for example `http://100.80.90.100:80`; it does not accept DNS names, LAN/public addresses, HTTPS, paths, query strings, or URL credentials.
5. Connect Tailscale and select **Test connection and load targets**. This authenticates and reads the address book without waking a PC. Select the correct saved target, then **Save**.
6. While that PC is offline, **Power > Wake PC** uses its saved relay. Existing launcher shortcuts and widgets use the same selected wake route.

Choose **Direct local Wi-Fi** and save to return that PC to existing local sending, configured separately under **Settings > Wake-on-LAN**. Wake routing is explicit and independent of Automatic/Local/Tailscale/Bluetooth PC connection preferences. There is no automatic local/relay fallback or command replay. A successful relay response shows **Wake packet sent. Waiting for PC**; the existing pinned status connection confirms when the actual PC is online.

Relay credentials are shared by reference across PC profiles. Editing a saved relay updates its endpoint/password for every profile using it. **Remove saved relay** removes its stored credential; profiles still referencing it fail with a configuration error until deliberately reconfigured. It does not revoke that credential on the relay itself. Save errors do not silently select another wake path.

Validation covers automated protocol/storage/UI checks, a physical Android-to-board Tailscale test using a fictional saved MAC, and owner-confirmed relay wake from Sleep on an Ethernet-connected laptop followed by app reconnection. A direct local Hibernate wake attempt failed in that configuration; Hibernate/shutdown relay wake and home-desktop deployment remain unverified. Physical developer tests require the isolated package runner described in the [mobile README](../mobile/README.md#relay-device-test).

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
| Server trust | The initial HTTP adapter depends on the user-configured Tailscale VPN; future HTTPS protocols require server verification |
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

Stock authentication grants an administrator session rather than wake-only permission, and the embedded web interface uses HTTP. The editor discloses this permission and transport choice. Wake-only authorization remains a desired future protocol improvement; changing an admin password alone does not reduce its permissions. This protocol can run on any compatible implementation; it does not require ESP32-specific logic in the mobile UI.

Upstream references: [RecoveryGateway 3.1.3 API source](https://github.com/Mattboxx/RecoveryGateway/blob/v3.1.3/main/web_ui.c), [packet sender](https://github.com/Mattboxx/RecoveryGateway/blob/v3.1.3/main/wol.c), [Tailscale wake-helper explanation](https://tailscale.com/blog/wake-on-lan-tailscale-upsnap).

## Implementation and documentation milestones

1. Finalize the initial adapter and transport/authentication decisions, including any intentionally limited test mode.
2. Implement relay configuration, secure credentials, per-PC mapping, non-waking connection tests, feedback, and recovery. Document exact supported versions and configuration steps alongside delivery.
3. Verify with a fake target and packet receiver before using a real PC. Test unauthorized requests, wrong targets, unavailable relays, uncertain replies, and retained settings independently of physical wake support.
4. Verify actual wake from supported power states on a target LAN and recovery over cellular. Environment-specific physical tests may remain deferred while development proceeds; report their absence explicitly.
5. Publish a stable wire specification and compatibility checklist only after implementation and interoperability tests. Version incompatible changes and document migration separately from app versions.

Firmware setup, board GPIOs, dashboard design, monitoring, and device releases belong to the independent relay project. This app guide must remain usable after that project's temporary directory is moved out of the TapMyPC checkout.

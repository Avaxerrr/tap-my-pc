# Build a TMP-compatible wake device

Use this guide to implement a wake service on a Raspberry Pi, router,
microcontroller or another always-on host. For configuring the Android app,
start with the [Wake PC setup guide](wake-settings.md).

This document contains the implementation steps and the canonical wire contract.
The existing filename is retained for published links. The protocol is a project
**experimental draft**, revision `1-draft.1`, not an industry standard. This
cleanup does not change the revision, endpoints or enrollment format. Stock
RecoveryGateway uses a separate supported adapter, described below.

Quick navigation: [implementation steps](#implementation-path),
[Android compatibility](#current-android-compatibility-profile),
[enrollment example](#enrollment-example-and-field-meanings),
[HTTP endpoints](#draft-wire-interface),
[validation checklist](#validation-and-compatibility-checklist),
[RecoveryGateway adapter](#existing-recoverygateway-adapter).

## Implementation path

1. **Choose the host and LAN sender.** Keep it powered on the target PC's LAN.
   Implement a Wake-on-LAN magic packet: six `FF` bytes followed by the target's
   six MAC bytes repeated sixteen times. Select the interface, destination and
   UDP port on the device; do not let a request supply arbitrary packet data or
   destinations. No TapMyPC desktop installation is needed on this host.
2. **Create a persistent HTTPS identity.** Generate and protect a private key and
   certificate, plus a stable device `relay_id`. Compute `spki_sha256` from the
   certificate's DER SubjectPublicKeyInfo, not the entire certificate or PEM
   text. Keep the key on the device. Current Android enrollment uses that key
   pin and checks certificate validity; it needs a correct clock.
3. **Provision separate wake access.** Generate at least 32 random bytes with a
   cryptographic random generator; unpadded base64url encoding fits the Android
   token format. Associate each credential with permitted PC adapter MACs.
   Persist a verifier, permissions and revocation state. Keep administrator
   authentication separate. Physical approval is one implementation choice,
   not a protocol requirement; four credential slots is not a protocol limit.
4. **Implement the two required endpoints.** Authenticate `GET /wake-relay/v1/info`
   without sending packets. On `POST /wake-relay/v1/wake`, authenticate, validate
   input and enforce this credential's target permissions before sending the
   bounded packet burst. Match the response bodies in the wire reference below.
   Target listing, dashboard UI and QR rendering are optional.
5. **Export enrollment through trusted provisioning.** Supply the identity, pin
   and token in the JSON envelope below, optionally with addresses and adapter
   hints. Deliver it as a UTF-8 file or QR through an authenticated administrator
   interface or trusted local provisioning. Never expose the private key or
   place enrollment secrets on an unverified HTTP page.
6. **Verify without waking a real PC first.** Use a fictional locally administered
   MAC and a packet receiver on a test network to check rejection paths, packet
   counts and non-waking checks. Then import into TMP, review, test and save using
   the [app instructions](wake-settings.md#set-up-a-tmp-compatible-wake-device).
   Coordinate real Sleep/wake tests with the owner afterward.
7. **Implement maintenance and recovery.** Preserve identity and permissions across
   restart, support revocation, and renew certificates before expiry. Same-key
   renewal preserves TMP's pin; replacing the key requires explicit re-enrollment.
   Provide recovery for an expired certificate or lost key. A self-signed
   certificate can work with TMP's enrolled pin while still warning in a browser.

These steps are a language-independent implementation recipe, not a ready-made
server or a substitute for the validation checklist at the end of this document.

## Current Android compatibility profile

| Item | Accepted by the current app |
| --- | --- |
| Protocol | `wake-relay`, major `1`, exact revision `1-draft.1` |
| Device identity | Nonempty stable `relay_id` (at most 128 characters); enrolled SHA-256 SPKI pin, 64 lowercase hexadecimal characters |
| Wake token | 32–128 characters from `A–Z`, `a–z`, `0–9`, `.`, `_`, `~`, `-`; use at least 256 bits of generated entropy |
| Addresses | HTTPS numeric IPv4 origins with optional port; no DNS names, IPv6, paths, URL credentials, query or fragment |
| Reachability | Home-network address, remote address, or both; tailnet remote addresses require a matching VPN route |
| QR/file enrollment | UTF-8 JSON, at most 8 KiB; format and revision below; up to twelve distinct adapter hints |
| Wake response | Matching request UUID, `packet_submitted`, `not_verified` |
| Packet burst | Advertised integer maximum from 1 to 3 |

The protocol's broader design allows other trust/address profiles, but those are
not automatically supported by this Android adapter. Tailscale is a possible
remote route, not a requirement for a local-only device. Other network products
have not been established as verified integrations.

## Purpose and boundaries

Allow an authorized client to ask an independently powered relay to send a local Wake-on-LAN packet. The target PC can already be asleep; it need not answer a preliminary probe. The phone checks the awake relay, not the sleeping target. Only the target PC's separately authenticated connection establishes TapMyPC readiness after wake.

Any suitable firmware or server may implement the protocol. It requires no ESP32, RecoveryGateway dashboard, TapMyPC PC installation on the relay, cloud account, Tailscale membership, or specific implementation language. Existing software with a different API may use a separate explicit client adapter. Arbitrary URLs/scripts are not a supported substitute for a protocol.

The minimum service exposes a non-waking authenticated check and a wake operation. Address-book listing, dashboard UI, discovery, QR enrollment, telemetry, and notifications are optional. A relay may accept a directly configured MAC without implementing an address-book API, but must still enforce administrator-provisioned target permissions.

## How TMP uses the service

This table describes the experimental app policy, not required UI behavior for every protocol client.

| Per-PC configuration | Wake behavior |
| --- | --- |
| No relay association | Existing direct local wake using saved MAC, IPv4 destination, and UDP port |
| Relay association, default policy | Use that relay; check its local endpoint first if configured, then its remote endpoint if needed |
| Explicit Direct local Wi-Fi selection | Use saved direct local wake; retain the relay association and credential for later |
| Broken/missing saved relay or credential | Configuration error; never reinterpret it as no association |

The app retains existing local wake settings when adding a relay. Selecting Direct local Wi-Fi must not require deleting or recreating the relay. PC connection preferences remain separate from wake policy. If the selected PC is already authenticated and reachable, the normal UI shows it online instead of offering a redundant wake.

Local and remote endpoints are optional alternatives for one enrolled relay. At least one endpoint is required. A local-only relay needs no VPN; a remote endpoint requires whichever network access its owner configured. No router port forwarding is required or enabled by the app. A generic secure relay does not require a numeric tailnet address; the existing stock adapter retains its narrower requirements.

For each explicit Wake action:

1. Snapshot the selected PC, relay reference, target MAC, endpoints, credential, and trust policy. Do not let a profile switch retarget an in-flight operation.
2. Verify TLS identity before sending credentials, then perform the authenticated non-waking check on the local candidate. A Wi-Fi SSID, private subnet, DNS result, or an IP address alone is not identity evidence.
3. If that candidate is unreachable or cannot establish the enrolled identity, send it no credential or wake request and consider the configured remote candidate with the same identity requirements. Retain a useful diagnostic for identity failures; never accept a replacement certificate automatically. A verified relay's authorization rejection, incompatible protocol, or mismatched relay ID ends the operation rather than trying to bypass it through another address.
4. Select one successfully verified endpoint and send exactly one wake POST. All automatic candidate selection ends before this POST is attempted.
5. Do not resend after timeout, connection loss, any HTTP rejection, or an invalid reply to the POST. Even a failed write can have delivered data. Show uncertain delivery when appropriate and allow a separate deliberate user action after checking the PC.
6. Use existing authenticated PC recovery to confirm readiness and show its actual connection route. Do not mark it online from relay acceptance, ping, or an open port.

Do not race wake POSTs, queue them for later network recovery, or silently fall back to direct local packets. A firmware's bounded packet burst is one operation and is distinct from client retries. If the selected endpoint disappears between check and POST, end that operation; the check cannot guarantee later delivery.

## Transport and enrollment proposal

Baseline: HTTPS with TLS 1.2 or newer, verified server identity, and a dedicated bearer credential. HTTPS remains required even when an endpoint is reachable through a VPN. Other secure transports require a separately specified profile or adapter; they cannot silently weaken this baseline.

Support two explicit trust models: ordinary platform certificate-chain/hostname validation, or deliberately enrolled relay certificate/public-key identity for self-hosted devices. The experimental pin profile uses lowercase hexadecimal SHA-256 of DER SubjectPublicKeyInfo, certificate validity checks, and TLS proof of possession of that enrolled key before sending credentials. Its explicit key pin is the identity anchor rather than PKI hostname/chain validation; it must be confined to that enrolled relay profile. QR/file enrollment is implemented in Android. Production lifecycle and complete trust-policy review remain acceptance gates for independent implementations. No global certificate bypass or acceptance of arbitrary self-signed certificates is allowed. A textual relay ID is an association check, not cryptographic identity proof.

Obtain trust information through an independently trusted provisioning step, such as physical USB confirmation or an already verified administrator connection. A QR code is only a convenient carrier; scanning data from an unverified HTTP page does not authenticate its contents. Never enroll by trusting whichever server answers a saved LAN address first. Advertised alternate addresses cannot expand the configured endpoint set automatically.

The owner provisions a random per-client wake-only token, proposed minimum 256 bits from a cryptographic random generator. The phone never needs the dashboard administrator password for this profile. Store the token in client secure storage; the relay stores a verifier of the random token rather than a recoverable token where feasible. Compare securely, provide individual revocation, and reject revoked credentials on every operation. Credential issuance UI/CLI and enrollment encoding remain outside the core wire API. OAuth login infrastructure is not required.

Transmit tokens only in `Authorization: Bearer <token>` after verifying TLS; never in URLs, discovery data, diagnostics, widgets, or ordinary exports. Successful and error responses use `Cache-Control: no-store`. All protected operations require authorization, including the non-waking check. Do not log authorization headers or pairing payloads.

The credential grants only connection checks, sending wake to explicitly permitted MACs, and optionally reading permitted target records. It cannot grant dashboard login, change target permissions, replace the address book, alter Wi-Fi/VPN settings, update firmware, issue credentials, or read other administrator data. Permission enforcement belongs on the relay, on every endpoint; hiding app buttons is insufficient.

## Optional TapMyPC enrollment envelope

Android 0.22.0 can scan or select a UTF-8 JSON enrollment of at most 8 KiB. The wrapper is separate from the wake request protocol and uses `format: "wake-relay-enrollment-1-experimental"`, `revision: "1-draft.1"`, and required `relay_id`, `spki_sha256`, `token`. Optional `name` (up to 64 characters), `local_endpoint`, `remote_endpoint` (numeric HTTPS IPv4 origins), and `macs` (up to twelve distinct unicast adapter MACs) simplify reviewed setup. `client_id` and public certificate metadata may be included. Never include a private key.

Both endpoints may be absent from an export for compatibility with older USB enrollment; the user must supply at least one before testing/saving a relay. The client reviews target hints rather than silently replacing a known PC adapter. Parsing/scanning must not transmit credentials, issue wake, or persist changes. A separate verified preflight precedes saving. Export requires trusted provisioning; the file/QR contains a bearer secret and must not appear in logs, ordinary status responses or unencrypted dashboard pages. The wrapper does not require other relay implementations to use USB, a button, a dashboard, or the same internal key-generation process.

### Enrollment example and field meanings

This is a syntactically valid illustration using fictional values. Generate a
real token and derive the real fingerprint; never deploy these sample secrets.
The example address is reserved for documentation and is not reachable.

```json
{
  "format": "wake-relay-enrollment-1-experimental",
  "revision": "1-draft.1",
  "name": "Example home wake device",
  "relay_id": "relay-example-01",
  "spki_sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
  "token": "EXAMPLE_ONLY_REPLACE_WITH_RANDOM_256_BIT_TOKEN",
  "local_endpoint": "https://192.0.2.20:9443",
  "macs": ["02:10:20:30:40:50"]
}
```

| Field | What your implementation supplies |
| --- | --- |
| `format`, `revision` | Exact wrapper/version strings above; keep `experimental` in the format even though the UI says TMP-compatible device |
| `relay_id` | Persistent device identifier; identical in enrollment and authenticated `info` |
| `spki_sha256` | SHA-256 of the device certificate's DER public-key information, lowercase hex |
| `token` | One generated wake-only bearer secret; never the dashboard password |
| `name` | Optional display label, at most 64 characters |
| `local_endpoint`, `remote_endpoint` | Optional HTTPS IPv4 origins of this same device; at least one is needed before saving in TMP |
| `macs` | Optional adapter hints; these do not replace server-side permission checks |

The smaller manual **Wake credential JSON** contains only `relay_id`,
`spki_sha256` and `token`; the app's separate address fields supply its endpoints.
A file/QR import requires the wrapper `format` and `revision` as well. Neither
format contains the private key. JSON packages several enrollment values; the
actual HTTP authorization uses only the bearer token.

## Draft wire interface

Use the versioned base path `/wake-relay/v1`. All examples contain fictional identifiers. Clients require protocol major 1 and exact draft revision agreement during experiments; draft compatibility must not be inferred from the path alone. Incompatible stable versions require a new major path. Draft revision is independent of app/firmware versions.

Common framing: UTF-8 JSON objects, `application/json`, bounded bodies, and no automatic redirects. Unknown response fields can be ignored; missing or incorrectly typed required fields fail. Servers reject unknown command fields to avoid silently ignoring requested behavior. Provide HTTP/1.1 support; the prototype may initially use Content-Length framing, with broader HTTP framing support decided before stability.

### Non-waking check — required

`GET /wake-relay/v1/info` with the dedicated credential returns HTTP 200:

```json
{
  "protocol": "wake-relay",
  "major": 1,
  "revision": "1-draft.1",
  "relay_id": "relay-example-01",
  "features": [],
  "target_types": ["mac"],
  "max_packet_burst": 3
}
```

The relay ID is stable across ordinary restarts and shared by its local/remote endpoints. Factory reset or intentional replacement requires enrollment again. `max_packet_burst` is the maximum number of magic packets in one accepted operation; proposed baseline range is 1–3. This endpoint must not send wake packets, modify settings, or require a response from the target PC. It confirms protocol, relay association, and client authorization, not target membership when listing is unavailable.

### Wake — required

`POST /wake-relay/v1/wake` with the credential and body:

```json
{
  "request_id": "f7c11d47-441b-4bc2-9d49-000000000001",
  "target": {"mac": "02:10:20:30:40:50"}
}
```

The client generates a fresh UUID for each deliberate operation. MACs are six-byte unicast addresses, normalized to uppercase colon-separated form; all-zero and multicast addresses are rejected. A client may obtain the MAC from verified PC metadata, manual entry, or the optional target list. The relay administrator determines permitted MACs and the LAN interface/destination/port. The wire request cannot supply an arbitrary destination, packet bytes, shell command, or forwarding rule.

After the sender has successfully submitted its bounded packet burst, return HTTP 200:

```json
{
  "request_id": "f7c11d47-441b-4bc2-9d49-000000000001",
  "result": "packet_submitted",
  "device_state": "not_verified"
}
```

The request ID must match, and the two result values must match exactly. Do not acknowledge queued future work as packet submission. An error after partial transmission can still mean that the PC received a packet. The ID provides correlation only: this draft does not promise persistent duplicate suppression or exactly-once execution. Clients must not retry a POST with either the same or a different ID automatically. TLS protects the request in transit; it does not prevent an authorized token holder deliberately issuing new operations.

### Permitted targets — optional

Only when `features` contains `targets`, `GET /wake-relay/v1/targets` returns HTTP 200:

```json
{"targets": [{"name": "Example PC", "mac": "02:10:20:30:40:50"}]}
```

Return only targets allowed for this credential, with unique MACs. No credential/address-book editing API is implied. Without this feature the client provides manual/verified MAC entry and explains that the connection test does not validate target membership. It must not block saving merely because listing is unsupported. Invalid or empty configured MACs still cannot be saved.

### Errors and limits

Errors use a bounded JSON body such as `{"error":"target_unavailable"}`. The status code remains authoritative if an error body cannot be parsed.

| HTTP status | Meaning |
| --- | --- |
| 400 | Invalid request; no send attempted for invalid input |
| 401 | Missing, invalid, expired, or revoked credential; include `WWW-Authenticate: Bearer` |
| 403 | Valid credential lacks permission for this operation |
| 404 | Unknown endpoint, or target absent/not permitted; do not disclose unauthorized target existence |
| 408 | Incomplete/late request input; do not replay a wake automatically |
| 413 | Request exceeds accepted bounds |
| 429 | Rate limited; a client must not schedule automatic wake retries |
| 503 | Sender unavailable or failed; partial packet delivery may have occurred |

Authenticate and authorize before dispatching, validate bodies before sending, and do not expose secrets in errors. Proposed baseline limits: request body 1 KiB, total response body 16 KiB, headers 8 KiB, token length at most 128 ASCII characters, and at most 64 optional target records within the response limit. A target name is at most 64 Unicode code points. Servers bound clients, connections, input parsing, and request duration and rate-limit control operations.

Proposed Android budgets: at most 4 seconds for each candidate's connect/TLS/info check, 6 seconds for the selected wake exchange, and 15 seconds overall for the relay action. Unsupported timing on the board is a feasibility result to resolve, not grounds for unbounded waits. PC readiness recovery has a separate existing lifecycle. Exact server concurrency, send burst duration, rate limits, and TLS memory budgets remain to be measured and frozen before stable publication.

## Validation and compatibility checklist

Keep the current RecoveryGateway 3.1.3 adapter explicitly identified as its administrator-session, tailnet-only HTTP protocol. It does not implement this draft. Never reuse its password as a new wake token, probe new APIs with it, or silently migrate saved credentials/trust. Existing users retain their working configuration until they explicitly enroll a supported new profile. Adding adapters remains proportional to actual integrations; no general plugin framework is required.

The Android adapter supports reviewed QR/file and manual enrollment with SPKI
pinning. A separate reference firmware has exercised credential management and
same-key certificate renewal; it is not bundled into TMP builds. Those results
do not validate a new implementation's lifecycle or establish interoperability.
Before calling the protocol stable, verify:

- Local access without Tailscale, remote access with the configured network, and matching enrolled relay identity on both addresses.
- An unrelated device at the saved local IP never receives credentials; connection failure can select the trusted remote endpoint before the POST.
- Wrong identity, revoked token, unauthorized target, malformed input, unsupported revision, and rate limiting fail without an unauthorized send.
- Non-waking checks send zero magic packets; one accepted action produces only its documented burst. Lost/partial replies and network changes never cause a second POST or local packet fallback.
- A minimal independent relay with only `info` and `wake` works with manually supplied MACs and no dashboard, discovery, or target-list API.
- Target isolation across profiles and credentials, restart persistence, revocation, intentional key rotation/re-enrollment, secure storage/export exclusion, and separate pinned PC recovery.
- RecoveryGateway configurations and standalone direct local wake continue working; no firmware upgrade is required for users who keep those options.

The board's implementation plan belongs to its own project and must reference this specification rather than maintain a second wire contract. No board-folder dependency is introduced into TapMyPC builds or public documentation.

Transport reference: [RFC 6750 bearer token usage](https://www.rfc-editor.org/rfc/rfc6750.html) describes the Authorization header and the need to protect bearer credentials in storage and transport. This draft uses that HTTP authentication method; it does not require an OAuth authorization server.

## Existing RecoveryGateway adapter

For user setup, see [Set up RecoveryGateway](wake-settings.md#set-up-recoverygateway).
This adapter is an alternative API integration; implementing it does not implement
the secure draft above.

API evaluation covered stock RecoveryGateway 3.1.3. Its existing protocol is implemented as a client adapter, not the proposed generic wire contract. Compatibility with other firmware versions requires matching these semantics and verification; the 3.x label does not guarantee every future release.

| Operation | Existing endpoint and semantics |
| --- | --- |
| Authenticate | `/api/auth/challenge` and `/api/auth/login`: PBKDF2/HMAC challenge proof followed by a session cookie |
| Read targets | `GET /api/wol`: saved devices with MAC, name, destination, and port |
| Send wake | `POST /api/wol/send` with exactly one saved MAC or index; prefer MAC for stable association |
| Result | `ok`, `magic_packet_sent`, and `device_state: "not_verified"` distinguish submission from device recovery |

One accepted request sends three magic packets as a bounded firmware burst. The MAC must already exist in its saved target list. Configuring that list remains a relay administration task; the mobile wake action should not replace the address book.

Stock authentication grants an administrator session rather than wake-only permission, and the embedded web interface uses HTTP. The editor discloses this permission and transport choice. Wake-only authorization requires the separate secure adapter and compatible firmware; changing an admin password alone does not reduce its permissions. This protocol can run on any compatible implementation; it does not require ESP32-specific logic in the mobile UI.

Upstream references: [RecoveryGateway 3.1.3 API source](https://github.com/Mattboxx/RecoveryGateway/blob/v3.1.3/main/web_ui.c), [packet sender](https://github.com/Mattboxx/RecoveryGateway/blob/v3.1.3/main/wol.c), [Tailscale wake-helper explanation](https://tailscale.com/blog/wake-on-lan-tailscale-upsnap).


The Android transport accepts HTTP numeric addresses in `100.64.0.0/10` with an
optional port and requires an active matching VPN route. It binds each exchange
to that VPN, with no DNS lookup, proxy, redirect, ordinary-LAN fallback or replay.
It validates supported API operations, bounds headers and response bodies
(16 KiB), and accepts the tested Content-Length JSON framing. Unsupported
transfer/content encodings fail closed. Session cookies stay in memory and are
logged out after the operation; the administrator password is stored separately
from PC pairing credentials.

Android verifies the VPN route, not the VPN provider's identity. The owner must
configure the trusted VPN and allow TMP in its per-app rules. Password
challenge-response alone does not encrypt HTTP requests, cookies or responses.
Do not silently migrate this administrator password into a wake-only token or
send it to the secure draft endpoints.

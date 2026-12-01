# Wake relay protocol — experimental draft

Status: experimental draft, revision `1-draft.1`, November 30, 2026. Android 0.21.0 is the first candidate adapter; a separate prototype firmware has hardware evidence for this draft. Stock RecoveryGateway does not implement it. Names, fields, and limits may change before interoperability testing. This is an openly documented project protocol, not an industry standard. Existing Android 0.20.0 behavior is documented in [wake relay integration](wake-relay.md).

## Purpose and boundaries

Allow an authorized client to ask an independently powered relay to send a local Wake-on-LAN packet. The target PC can already be asleep; it need not answer a preliminary probe. The phone checks the awake relay, not the sleeping target. Only the target PC's separately authenticated connection establishes TapMyPC readiness after wake.

Any suitable firmware or server may implement the protocol. It requires no ESP32, RecoveryGateway dashboard, TapMyPC PC installation on the relay, cloud account, Tailscale membership, or specific implementation language. Existing software with a different API may use a separate explicit client adapter. Arbitrary URLs/scripts are not a supported substitute for a protocol.

The minimum service exposes a non-waking authenticated check and a wake operation. Address-book listing, dashboard UI, discovery, QR enrollment, telemetry, and notifications are optional. A relay may accept a directly configured MAC without implementing an address-book API, but must still enforce administrator-provisioned target permissions.

## TapMyPC experimental behavior

This table describes the experimental app policy, not required UI behavior for every protocol client.

| Per-PC configuration | Wake behavior |
| --- | --- |
| No relay association | Existing direct local wake using saved MAC, IPv4 destination, and UDP port |
| Relay association, default policy | Use that relay; check its local endpoint first if configured, then its remote endpoint if needed |
| Explicit Local only override | Use saved direct local wake; retain the relay association and credential for later |
| Broken/missing saved relay or credential | Configuration error; never reinterpret it as no association |

The app retains existing local wake settings when adding a relay. Selecting Local only must not require deleting or recreating the relay. PC connection preferences remain separate from wake policy. If the selected PC is already authenticated and reachable, the normal UI shows it online instead of offering a redundant wake.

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

Support two explicit trust models: ordinary platform certificate-chain/hostname validation, or deliberately enrolled relay certificate/public-key identity for self-hosted devices. The experimental pin profile uses lowercase hexadecimal SHA-256 of DER SubjectPublicKeyInfo, certificate validity checks, and TLS proof of possession of that enrolled key before sending credentials. Its explicit key pin is the identity anchor rather than PKI hostname/chain validation; it must be confined to that enrolled relay profile. Enrollment packaging, production renewal/key rotation and complete validation-policy review remain implementation gates. No global certificate bypass or acceptance of arbitrary self-signed certificates is allowed. A textual relay ID is an association check, not cryptographic identity proof.

Obtain trust information through an independently trusted provisioning step, such as physical USB confirmation or an already verified administrator connection. A QR code is only a convenient carrier; scanning data from an unverified HTTP page does not authenticate its contents. Never enroll by trusting whichever server answers a saved LAN address first. Advertised alternate addresses cannot expand the configured endpoint set automatically.

The owner provisions a random per-client wake-only token, proposed minimum 256 bits from a cryptographic random generator. The phone never needs the dashboard administrator password for this profile. Store the token in client secure storage; the relay stores a verifier of the random token rather than a recoverable token where feasible. Compare securely, provide individual revocation, and reject revoked credentials on every operation. Credential issuance UI/CLI and enrollment encoding remain outside the core wire API. OAuth login infrastructure is not required.

Transmit tokens only in `Authorization: Bearer <token>` after verifying TLS; never in URLs, discovery data, diagnostics, widgets, or ordinary exports. Successful and error responses use `Cache-Control: no-store`. All protected operations require authorization, including the non-waking check. Do not log authorization headers or pairing payloads.

The credential grants only connection checks, sending wake to explicitly permitted MACs, and optionally reading permitted target records. It cannot grant dashboard login, change target permissions, replace the address book, alter Wi-Fi/VPN settings, update firmware, issue credentials, or read other administrator data. Permission enforcement belongs on the relay, on every endpoint; hiding app buttons is insufficient.

## Optional TapMyPC enrollment envelope

Android 0.22.0 can scan or select a UTF-8 JSON enrollment of at most 8 KiB. The wrapper is separate from the wake request protocol and uses `format: "wake-relay-enrollment-1-experimental"`, `revision: "1-draft.1"`, and required `relay_id`, `spki_sha256`, `token`. Optional `name` (up to 64 characters), `local_endpoint`, `remote_endpoint` (numeric HTTPS IPv4 origins), and `macs` (up to twelve distinct unicast adapter MACs) simplify reviewed setup. `client_id` and public certificate metadata may be included. Never include a private key.

Both endpoints may be absent from an export for compatibility with older USB enrollment; the user must supply at least one before testing/saving a relay. The client reviews target hints rather than silently replacing a known PC adapter. Parsing/scanning must not transmit credentials, issue wake, or persist changes. A separate verified preflight precedes saving. Export requires trusted provisioning; the file/QR contains a bearer secret and must not appear in logs, ordinary status responses or unencrypted dashboard pages. The wrapper does not require other relay implementations to use USB, a button, a dashboard, or the same internal key-generation process.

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

## Compatibility, migration, and acceptance gates

Keep the current RecoveryGateway 3.1.3 adapter explicitly identified as its administrator-session, tailnet-only HTTP protocol. It does not implement this draft. Never reuse its password as a new wake token, probe new APIs with it, or silently migrate saved credentials/trust. Existing users retain their working configuration until they explicitly enroll a supported new profile. Adding adapters remains proportional to actual integrations; no general plugin framework is required.

The first candidate profile uses explicit trusted JSON import and SPKI pinning, with numeric HTTPS IPv4 endpoints. The separate prototype has a bounded credential/target store and combined-service hardware measurements. The prototype supports a physically authorized manual USB same-key certificate renewal, verified with an existing phone enrollment. Automatic renewal/key rotation, broader enrollment UX and full trust-policy review remain gates for unattended deployment; manual renewal is not a maintenance-free lifecycle. Before calling the protocol stable, verify:

- Local access without Tailscale, remote access with the configured network, and matching enrolled relay identity on both addresses.
- An unrelated device at the saved local IP never receives credentials; connection failure can select the trusted remote endpoint before the POST.
- Wrong identity, revoked token, unauthorized target, malformed input, unsupported revision, and rate limiting fail without an unauthorized send.
- Non-waking checks send zero magic packets; one accepted action produces only its documented burst. Lost/partial replies and network changes never cause a second POST or local packet fallback.
- A minimal independent relay with only `info` and `wake` works with manually supplied MACs and no dashboard, discovery, or target-list API.
- Target isolation across profiles and credentials, restart persistence, revocation, intentional key rotation/re-enrollment, secure storage/export exclusion, and separate pinned PC recovery.
- RecoveryGateway legacy configurations and standalone direct local wake continue working; no firmware upgrade is required for users who keep those options.

The board's implementation plan belongs to its own project and must reference this specification rather than maintain a second wire contract. No board-folder dependency is introduced into TapMyPC builds or public documentation.

Transport reference: [RFC 6750 bearer token usage](https://www.rfc-editor.org/rfc/rfc6750.html) describes the Authorization header and the need to protect bearer credentials in storage and transport. This draft uses that HTTP authentication method; it does not require an OAuth authorization server.

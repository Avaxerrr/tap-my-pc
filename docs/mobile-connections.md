# Mobile connections

The Flutter Android app keeps a separate protected profile for each paired PC.
LAN, Tailscale and Classic Bluetooth RFCOMM use the same authenticated API and
saved PC identity. First enrollment uses a verified network connection; Bluetooth
cannot enroll a new client. See [setup](setup.md) and [Bluetooth](bluetooth.md).

## Pairing and stored trust

Open Pair a Phone locally on the PC, then scan the QR or enter the code/address
and compare the displayed fingerprint. Invitations expire, are single-use, and
share the PC's persistent failure budget. Listener refresh, Stop/Start and app
restart do not bypass lockout or reopen enrollment. Generate a new invitation
locally when needed.

The phone verifies the supplied leaf fingerprint before transmitting the pairing
secret. It derives the stable SHA-256 SubjectPublicKeyInfo pin from that verified
TLS peer, not from discovery. Protected storage keeps the credential, identity,
endpoint hints and per-PC preferences. Forgetting a phone profile is separate
from revoking its credential on the PC.

## Certificate renewal and recovery

Normal certificate renewal retains the Windows identity key. Android accepts a
valid renewed certificate with the verified key pin and preserves the credential.
Certificate dates and the device clocks still matter. Older leaf-only profiles
learn the key pin only through a successful verified connection; if renewal
happens first, they may need re-pairing.

Explicit connection-identity recovery replaces the key and revokes existing
phones and invitations. Re-pair the deliberately selected PC. A browser may need
a new manually verified certificate exception after renewal or recovery.
Do not reset identity merely to diagnose a router or transport timeout.

## Automatic connection behavior

Settings → Connection selects Automatic, Local network only, Tailscale only or
Bluetooth only. Local and Tailscale endpoints are separate slots; exact-endpoint
verification precedes saving an edited address. The editor preserves the other
slot and the selected preference. Choosing a forced mode does not fall back to
a different transport.

Automatic prefers a verified local route, then configured Tailscale, then
Bluetooth. Discovery supplies bounded, expiring identity-matched address hints;
HTTPS verifies trust before any credentials are sent. Authenticated status and
pairing responses can supply eligible adapter alternatives, but installed
adapters are not automatically treated as active listeners. Public-network
approval and connection-mode boundaries remain enforced.

Recovery considers a bounded set of local candidates, the saved Tailscale slot
and Bluetooth when allowed. Local status waits are capped at four seconds,
Tailscale at eight seconds and Bluetooth at 25 seconds. A pass with all routes
can take up to 49 seconds of configured waits, plus initial failure detection,
listener reconciliation and scheduling time. These are budgets, not guaranteed
wall-clock recovery times.

While using a healthy fallback, one separate status-only probe can check a
preferred route without discarding the working client. Candidates rotate on the
retry cadence and are adopted at a safe boundary when a command is not busy.
Failed preference checks do not mark a healthy fallback offline. Commands are
never redirected to another PC or automatically replayed.

## Multiple PCs

A foreground pool owns up to four per-PC clients and their cached status, device
lists and Stats. Unselected sessions expire after 30 seconds without use.
Recent verification can supply a warm selection while fresh status is requested.
Credential/mode/address changes invalidate the associated session. App pause
closes the pool, and late results cannot restore a disposed session or overwrite
another PC's visible readings.

Other saved PCs have bounded foreground availability checks. Unselected Bluetooth
streams are released; small Stats prefetches apply to network sessions, not to
background Bluetooth streams. Viewer and audio streaming are on demand. Cold,
expired or unavailable PCs still require verification; cached readings are
labeled when stale and cannot guarantee current state.

PC timers continue when the phone disconnects. Power confirmations keep the
selected PC visible. The desktop badge reflects recent authenticated activity,
including requests whose operation might later fail; see
[connection feedback](action-feedback.md#main-window-connection-indicator).

## Request ownership and feedback

One HTTP deadline covers opening/queueing, request preparation, response headers
and body consumption. Expiry aborts opened requests, cancels incomplete bodies
and rejects late queued opens before dispatch. A consumed HTTP error retains its
healthy connection. HTTP 429 honors Retry-After while preserving the route;
authentication rejection requires re-pairing.

A successful status read establishes reachability even if an optional device list
fails. The affected list shows its own error and can refresh independently.
Post-command read refreshes are coalesced and reload affected device categories.
A lost response does not authorize automatic command replay, since the original
operation may already have run.

## Reachability and diagnostics

Saved pairing cannot make blocked traffic pass. Guest Wi-Fi, access-point/client
isolation, Windows profile/firewall policy, VPN routing and stale addresses can
all affect reachability. Ethernet does not guarantee an isolated wireless phone
can reach the PC. Use an allowed route or network; do not disable managed-network
protections or expose the command port publicly.

Android Settings → Advanced → Connection diagnostics shows request IDs and UTC
times. Compare those with the PC's receipt/prepared-response and transport events.
Capture logs promptly because rings are bounded; a missing entry alone does not
identify a cause. Reports may include network addresses. See
[security](security.md) and [known limitations](known-limitations.md).

## References

- [Android discovery](https://developer.android.com/develop/connectivity/wifi/use-nsd)
- [Android Keystore](https://developer.android.com/privacy-and-security/keystore)
- [Tailscale setup](tailscale.md)

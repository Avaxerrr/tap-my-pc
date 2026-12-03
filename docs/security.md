# Connection security and review limits

TapMyPC controls a signed-in Windows user's PC over approved LAN, opt-in Tailscale
and authenticated Android Bluetooth routes. Direct public-internet exposure is
outside the supported scope. Enrollment and local revocation are security
boundaries because paired clients can invoke powerful actions.

## Authentication and transport

Android verifies the enrolled certificate or its verified identity-key pin before
sending credentials on every route. Discovery and endpoint hints provide no
authority. Bluetooth forwards opaque TLS bytes to an owned loopback listener;
there is no unauthenticated alternate command protocol. Enrollment is performed
over a network connection, using a local single-use invitation.

Native clients use bearer credentials; the PC stores hashes. The browser uses a
Secure, HttpOnly, SameSite cookie, explicit browser request headers and same-origin
mutation checks. No general CORS access is enabled. Cookies do not isolate HTTPS
ports on the same host, and browser certificate verification remains manual.

Pairing has expiry, persistent failure/lockout state and a separate request budget.
Remote clients cannot reopen local enrollment. Revocation invalidates credentials
and stops streams whose authority has been removed. Same-key certificate renewal
preserves Android pairing; identity replacement requires explicit local recovery.

## Resource and command boundaries

Listeners bound ordinary connections and upgrades, HTTP headers/bodies and
TLS/header/idle waits. Native workers bound queues/permits. These limits reduce
unbounded resource retention; repeated handshakes or occupied slots can still
consume resources. See [the API contract](api.md) for current limits.

The PC owns timers and dispatch. Commands are authenticated, validated and never
automatically replayed after a lost response. A timeout does not prove that a
native action failed to execute. Applications are not force-closed by default.
Shortcuts are approved locally rather than accepting arbitrary remote programs.

## Local state and owner operations

Windows stores the identity key as a non-exportable user key and protects
application state with owner access controls. Invalid security state is preserved
and reported rather than replaced with open enrollment. Android profiles use
protected platform storage. Per-user protections do not defend against compromise
of that operating-system account.

Local management uses owner-only named-pipe IPC. The settings UI delegates
privileged operations to host services. An elevation prompt is requested only
for an explicit setup/cleanup action; remote API commands do not directly invoke
arbitrary elevated scripts.

Historical source and application rollback are separate concerns. Preserve
current credentials and revocations when restoring a prior host; an old pairing
backup could revive revoked access. See [the reference guide](csharp-reference.md).

## Firewall and capture integration

Public-network app consent is separate from Windows Firewall allowance. Consent
can close a listener immediately while an OS allowance remains until explicit
cleanup. Managed rules carry ownership metadata and a journal; changed,
conflicting, unowned or legacy rules are preserved rather than assumed owned.
A positive rule match is evidence about recognized rules, not proof that a router
or Windows policy permits a connection.

Remote Desktop uses separately granted viewer/audio permissions. The host checks
the managed capture service, executable/PID ownership and loopback listener before
forwarding. Removing audio permission can end audio while retaining the viewer.
Capture setup stages and verifies installer data locally through the Windows
helper; the elevated helper does not trust arbitrary supplied installer paths.

## Diagnostics and remaining review

Diagnostics use bounded logs and expiring verbose mode. Server event summaries
allow only selected timestamps, route/stage/status, request IDs and timings.
Full reports can include local network addresses. HTTP response preparation is
not proof of delivery. Review and redact reports before sharing; never include
pairing secrets, credentials, private keys or passwords.

Automated checks and targeted device testing are useful regression evidence,
not a complete security audit. Wider driver/network coverage, malformed-input
stress, interruption recovery, deployment and long-running stability remain
important. See [known limitations](known-limitations.md),
[architecture](architecture.md), and [setup](setup.md).

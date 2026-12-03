# Known limitations

TapMyPC is a development application. Implemented features and passing automated
tests do not establish complete compatibility with every PC, driver or network.

## Platforms and deployment

- The desktop app currently supports Windows x64. Portable Rust rules and the
  egui UI are reusable, but Linux/macOS need native adapters, protected identity
  storage, local IPC, tray integration, capture support and packaging.
- Android is supported; iOS is deferred. The browser remote requires manually
  accepting the PC certificate after checking its identity.
- Windows packages are folder deployments. Keep both executables, notices and the
  package manifest together. Startup, clean-machine installation, recovery and
  longer resource-stability testing remain part of release acceptance.

## Connections and freshness

An intermittent Bluetooth status-read stall has been observed. Request cleanup,
radio-state handling and diagnostic tracing have been improved, but the original
cause is not conclusively identified. Longer Bluetooth use and repeated network,
radio, app-lifecycle and desktop sleep/resume transitions remain important checks.

Bluetooth needs Classic RFCOMM support, compatible drivers and Windows/Android
pairing. Tailscale requires both devices to be connected to the tailnet. Saved
pairing cannot overcome firewall, router client isolation or an unavailable PC.

Warm PC selection can display per-PC cached readings immediately. Cold or
unreachable PCs still require verification; last-known data is not a guarantee
of current state. Remote commands are never automatically replayed after a lost
reply, because the original action might already have executed.

## Native features

Audio reads and monitor operations use bounded reply waits. An already-running
Windows native call may outlive its caller's timeout; it is not safe to assume a
timeout means non-execution. Radio-status reads use cancellable asynchronous
queries, and an unknown radio state is distinct from confirmed Off.

Monitor brightness/power support varies by hardware. Some screens require their
physical button to wake. Sleep, hibernate and Wake-on-LAN depend on Windows,
firmware, adapter capabilities and power state. An offline PC needs supported
hardware or another awake device to receive a wake request.

Remote Desktop is experimental and uses a managed UltraVNC capture service.
Viewer/audio behavior across sign-in screens, capture drivers and interruptions
requires wider compatibility testing. PC Stats needs the separate supported
collector enabled for local applications.

## C# comparison and recovery

The retained C# source is a reference, not a second active host. Keep a complete
verified binary backup if executable rollback is needed, and preserve current
pairing revocations rather than restoring old credentials. See the
[C# reference guide](csharp-reference.md) and [setup guide](setup.md).

# Set up Wake PC

Use **Settings → Wake PC** in the Android app to choose the PC adapter and how
its wake packet is sent. These settings are separate from the connection method
TMP uses to control the PC after it wakes.

## Before you start

- Pair the PC with TMP while it is awake.
- Enable Wake-on-LAN for a physical Ethernet or Wi-Fi adapter using the PC's
  firmware and driver settings. Support varies by hardware and power state.
- Use that **PC adapter's MAC address**, not the phone's or wake device's MAC.
- For remote wake, keep a separate wake device powered on the PC's home network.
  It must stay available while the PC sleeps.

Sleep, Hibernate and shutdown can have different wake support. Start with Sleep;
a successful connection test does not establish which power states will work.

## Choose the sending method

| Method | Use it when | What you need |
| --- | --- | --- |
| **Direct local Wi-Fi** | The phone is on the PC's home network | PC adapter MAC, local destination and UDP port |
| **TMP-compatible device** | A wake device implements TMP's secure draft protocol | Wake-only credential and trusted device identity; one or both HTTPS addresses |
| **RecoveryGateway** | The device uses the supported RecoveryGateway 3.x API | Its Tailscale address, dashboard administrator password and saved PC target |

TMP-compatible device describes software compatibility, not a hardware type.
Stock RecoveryGateway does not implement that secure draft interface.

## Direct wake on home Wi-Fi

1. Connect TMP to the awake PC. The Windows app supplies adapter and local-network
   wake settings when available.
2. Open **Settings → Wake PC** and check **PC wake adapter MAC address**.
3. Under **Send wake using**, choose **Direct local Wi-Fi**.
4. Expand **Local network details** to review **Destination IPv4** and **UDP port**.
   Detected settings normally use the subnet broadcast address and port 9.
5. Press **Save**. Direct setup does not need a device connection test.
6. Put the PC to Sleep, wait for TMP to show it offline, then use **Power → Wake PC**.
   Confirm both physical wake and TMP reconnection.

Manual values take priority over detected values. **Use automatic** resets the
local draft to detected values when available; **Save** applies it. **Back**
discards the draft. Local sending requires the home network; it does not make
broadcast packets work across the internet or every VPN.

## Set up a TMP-compatible wake device

### Create access on the device

Use the device's trusted provisioning process to create a wake-only credential
restricted to your intended PC adapters. A compatible secure dashboard may offer
an enrollment QR and a downloadable JSON file. Follow that implementation's
physical-approval instructions if required.

The phone/app access label identifies the credential. The allowed MACs identify
PC adapters. One credential can permit several PCs, but every PC still needs its
own TMP pairing and selected adapter. Credential capacity and permission-editing
features are implementation-specific.

Treat enrollment QR codes and files as secrets. The secure option does not need
the device's dashboard administrator password. Verify the dashboard/device
identity through a trusted setup before importing access.

### Import, test and save in TMP

1. Select the intended PC, then open **Settings → Wake PC**.
2. Choose **Add a wake device…** under **Send wake using**.
3. Select **TMP-compatible device** under **Compatibility type**.
4. Choose **Scan enrollment QR** or **Import enrollment file**.
5. Review the access label, device addresses and adapter. Choose only an adapter
   that belongs to the selected PC. A mismatch warning means its saved adapter
   is absent from the imported permissions; verify before choosing another MAC.
6. Choose **Use enrollment**, check the shared PC adapter, then **Test wake device**.
7. After a successful test, press **Save**.

Import review is offline and does not save access. The connection test verifies
the enrolled HTTPS identity and credential without sending a wake packet. It does
not prove permission for the selected adapter; the device enforces that when a
wake request is sent. After saving, test physical wake from a supported state.

### Addresses and manual settings

**Advanced details** contains the name, addresses and obscured credential JSON.
Use values supplied by trusted provisioning; do not invent a token or copy a
private identity key into TMP.

| Field | Meaning |
| --- | --- |
| **Wake device name** | A display name in TMP; shared when several PCs use this saved device |
| **Home-network address** | The wake device's HTTPS IPv4 address on home Wi-Fi |
| **Remote address** | The wake device's reachable HTTPS IPv4 address away from home, for example its Tailscale address |
| **Wake credential JSON** | The enrolled identity, public-key fingerprint and wake-only token |

Supply either address or both. Include the service port where required, for
example `https://192.0.2.20:9443` (illustrative, not a working device address).
Both addresses belong to the **wake device**, not the sleeping PC. Current TMP
accepts numeric IPv4 origins, not hostnames, IPv6, URL paths or HTTP for this type.
Home-network access needs no Tailscale. For a Tailscale remote address, enable
Tailscale on the phone and allow it to reach the device. Other network services
have not been verified as integrations; a generic label is not a compatibility
claim for Cloudflare, ZeroTier or NetBird.

## Set up RecoveryGateway

1. Add the PC's proven adapter MAC to the device's Wake-on-LAN address book.
2. In TMP, open **Settings → Wake PC → Add a wake device…**.
3. Select **RecoveryGateway** under **Compatibility type**.
4. Enter **Wake device name**, **Tailscale address** and **Dashboard administrator
   password**. The password is separate from PC pairing.
5. Enable Tailscale on the phone, then **Test connection and load targets**.
6. Select **PC target on wake device**, verify the shared adapter, and **Save**.

This adapter supports the RecoveryGateway 3.x API over HTTP inside an active VPN
route to a numeric Tailscale-range address. It does not accept arbitrary device
APIs or use the secure draft credential format. See [transport and authorization
limits](wake-relay.md) for details.

## Switch methods or manage saved access

- **Save** applies the displayed adapter to local settings and the PC's retained
  device binding. Opening this screen does not migrate older differing MACs.
- Switching methods keeps the local broadcast/port draft and saved device access.
  **Back** cancels unsaved edits. TMP sends through the explicitly saved method;
  it does not replay a wake through another method if the result is uncertain.
- Editing shared device details affects all PC profiles referencing that record.
  The compatibility type of a saved device is fixed; add a new record to change it.
- **Remove saved wake device** removes its credential from this phone. It does
  not revoke access on the device; revoke there as well if you intend to block it.
- If device permissions change, update the adapter selected in TMP separately.
  Do not assume adding a device permission pairs another PC with TMP.

## Troubleshooting

| What you see | What to check |
| --- | --- |
| Connection test fails | Device power, network route, address/port, credential revocation and certificate validity |
| Test passes but wake is rejected | Credential permission for this PC adapter, or the RecoveryGateway address-book target |
| Packet sent, PC stays offline | Adapter MAC, firmware/driver wake settings, network delivery and power-state support |
| Wake delivery is unconfirmed | Check the PC before deliberately trying again; TMP does not automatically replay |
| Browser certificate warning | A self-signed issuer may not be browser-trusted. TMP separately verifies the enrolled device key; same-key renewal does not install browser trust |

Do not disable certificate verification or install unverified trust roots to
hide a warning. Use the device's documented trusted setup and recovery process.

## Build a compatible wake device

A Raspberry Pi, router or microcontroller needs software implementing the
[TMP wake relay protocol, revision 1-draft.1](wake-relay-protocol.md), including
HTTPS identity verification, wake-only credentials, target permissions and the
specified request/response and enrollment formats. That document is the technical
contract; it remains a project draft, not an industry standard. A dashboard or
matching hardware alone does not provide compatibility.

TMP's existing adapter behavior and limitations are recorded in
[wake relay integration](wake-relay.md). Firmware provisioning, certificate
maintenance and recovery are owned by each device implementation and are not
provided merely by installing the TMP app.

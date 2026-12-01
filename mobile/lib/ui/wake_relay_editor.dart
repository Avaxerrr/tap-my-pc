import 'package:flutter/material.dart';
import 'dart:convert';
import 'package:flutter/services.dart';

import '../connection.dart';
import '../wake_relay.dart';
import '../secure_wake_relay.dart';
import '../wake_relay_enrollment.dart';
import 'wake_relay_enrollment_page.dart';

class WakeRelayEdit {
  final WakeRelayBinding? binding;
  const WakeRelayEdit(this.binding);
}

class WakeRelayEditor extends StatefulWidget {
  final PcProfile profile;
  final WakeRelayStore store;
  final RecoveryGatewayRelay client;
  final SecureWakeRelay secureClient;
  const WakeRelayEditor({
    super.key,
    required this.profile,
    this.store = const WakeRelayStore(),
    this.client = const RecoveryGatewayRelay(),
    this.secureClient = const SecureWakeRelay(),
  });
  @override
  State<WakeRelayEditor> createState() => _WakeRelayEditorState();
}

class _WakeRelayEditorState extends State<WakeRelayEditor> {
  final name = TextEditingController();
  final address = TextEditingController();
  final password = TextEditingController();
  final localAddress = TextEditingController();
  final credential = TextEditingController();
  final targetMac = TextEditingController();
  String kind = WakeRelayConfig.secureProtocol;
  final newId = WakeRelayConfig.newId();
  List<WakeRelayConfig> relays = [];
  List<RelayTarget>? targets;
  late String choice = widget.profile.wakeRelay?.localOnly == true
      ? 'local'
      : widget.profile.wakeRelay?.relayId ?? 'local';
  String? mac;
  String? message;
  bool busy = true, failed = false;
  bool manualDetails = false;
  WakeRelayEnrollment? enrollment;

  @override
  void initState() {
    super.initState();
    load();
  }

  Future<void> load() async {
    try {
      final saved = await widget.store.load();
      if (!mounted) return;
      setState(() {
        relays = saved;
        busy = false;
        select(choice);
      });
    } catch (_) {
      if (mounted) {
        setState(() {
          busy = false;
          failed = true;
          message =
              'Could not read saved relays. Close this screen and try again.';
        });
      }
    }
  }

  void select(String value) {
    choice = value;
    final saved = relays.where((r) => r.id == value).firstOrNull;
    manualDetails = saved != null;
    enrollment = null;
    name.text = saved?.name ?? '';
    address.text = saved?.endpoint ?? '';
    password.text = saved?.password ?? '';
    kind = saved?.kind ?? WakeRelayConfig.secureProtocol;
    localAddress.text = saved?.localEndpoint ?? '';
    credential.text = saved?.isSecure == true
        ? jsonEncode({
            'relay_id': saved!.relayIdentity,
            'spki_sha256': saved.spki,
            'token': saved.token,
          })
        : '';
    targets = null;
    mac = widget.profile.wakeRelay?.relayId == value
        ? widget.profile.wakeRelay?.mac
        : null;
    targetMac.text = mac ?? widget.profile.effectiveWakeOnLan?.mac ?? '';
    message = null;
    failed = false;
  }

  void changed(String _) => setState(() {
    targets = null;
    message = null;
  });

  Future<void> importEnrollment({required bool scan}) async {
    if (busy) return;
    setState(() => busy = true);
    try {
      WakeRelayEnrollment? imported;
      if (scan) {
        imported = await Navigator.push<WakeRelayEnrollment>(
          context,
          MaterialPageRoute(builder: (_) => const ScanWakeRelayPage()),
        );
      } else {
        final raw = await const MethodChannel(
          'dev.tapmypc/relay_enrollment',
        ).invokeMethod<String>('pickEnrollment');
        if (raw != null) imported = WakeRelayEnrollment.parse(raw);
      }
      if (!mounted || imported == null) return;
      // The modal review now owns interaction. Stop the loading indicator
      // underneath it; no editor controls can be changed through the dialog.
      setState(() => busy = false);
      final known = widget.profile.effectiveWakeOnLan?.mac;
      final selected = await reviewRelayEnrollment(
        context,
        imported,
        pcName: widget.profile.name,
        knownMac: known,
      );
      if (!mounted || selected == null) return;
      setState(() {
        enrollment = imported;
        name.text = imported!.name;
        localAddress.text = imported.localEndpoint;
        address.text = imported.remoteEndpoint;
        credential.text = imported.credentialJson();
        targetMac.text = selected;
        targets = null;
        failed = false;
        manualDetails =
            imported.localEndpoint.isEmpty && imported.remoteEndpoint.isEmpty;
        message =
            'Enrollment imported. Review the adapter MAC, then test the connection and save. No wake sent.';
      });
    } catch (error) {
      if (mounted) {
        setState(() {
          failed = true;
          message = error is FormatException
              ? error.message
              : 'Could not import enrollment. Choose the relay’s JSON file, scan its QR, or enter details manually.';
        });
      }
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  void help() => showDialog<void>(
    context: context,
    builder: (context) => AlertDialog(
      title: const Text('Wake relay setup'),
      scrollable: true,
      content: const Text(
        'Secure wake relay uses a separate wake-only credential. RecoveryGateway legacy uses its dashboard administrator password. The relay must implement the selected protocol; changing hardware alone does not make it compatible.\n\n'
        'On a compatible relay, open secure Wake access, sign in as administrator, choose allowed PC adapters and create access. If that implementation requires physical approval, hold BOOT after startup. Scan the resulting QR or import its enrollment file here. Older USB enrollment files and manual entry remain supported.\n\n'
        'Local and remote HTTPS addresses both belong to the relay, not the PC. Each is optional, but at least one is required. Local uses home Wi-Fi; a Tailscale remote address requires Tailscale.\n\n'
        'Use the selected PC’s wake-capable Wi-Fi or Ethernet MAC. Test connection does not wake it or prove target permission. After saving, test a supported power state.\n\n'
        'Treat QR codes and enrollment files as secrets. Removing a relay from TMP does not revoke its credential on the device.\n\n'
        'Experimental means the secure interface is a custom draft. The protocol is locked on saved relay profiles to avoid changing credential types accidentally.',
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const Text('Close'),
        ),
      ],
    ),
  );
  WakeRelayConfig configuration() {
    if (name.text.trim().isEmpty || name.text.trim().length > 64) {
      throw const FormatException(
        'Give the relay a name of up to 64 characters.',
      );
    }
    if (kind == WakeRelayConfig.secureProtocol) {
      if (credential.text.length > 8192) {
        throw const FormatException('Wake credential is too large.');
      }
      Map<String, dynamic> imported;
      try {
        final value = jsonDecode(credential.text);
        if (value is! Map<String, dynamic> ||
            value.containsKey('private_key') ||
            (value['format'] != null &&
                value['format'] != 'wake-relay-enrollment-1-experimental') ||
            (value['revision'] != null && value['revision'] != '1-draft.1')) {
          throw const FormatException();
        }
        imported = value;
      } catch (_) {
        throw const FormatException(
          'Paste a supported wake credential from trusted provisioning.',
        );
      }
      return WakeRelayConfig.fromJson({
        'id': relays.any((r) => r.id == choice) ? choice : newId,
        'name': name.text.trim(),
        'protocol': kind,
        'endpoint': address.text.trim(),
        'localEndpoint': localAddress.text.trim(),
        'token': imported['token'],
        'spki': imported['spki_sha256'],
        'relayIdentity': imported['relay_id'],
      });
    }
    if (password.text.isEmpty || password.text.length > 256) {
      throw const FormatException(
        'Enter the relay administrator password (up to 256 characters).',
      );
    }
    return WakeRelayConfig(
      id: relays.any((r) => r.id == choice) ? choice : newId,
      name: name.text.trim(),
      endpoint: relayEndpoint(address.text),
      password: password.text,
    );
  }

  Future<void> test() async {
    setState(() {
      busy = true;
      message = 'Connecting to relay…';
      failed = false;
    });
    try {
      if (kind == WakeRelayConfig.secureProtocol) {
        final config = configuration();
        relayMac(targetMac.text);
        final selected = await widget.secureClient.check(config);
        if (!mounted) return;
        setState(() {
          targets = [];
          message =
              'Connected using the ${selected.local ? 'local' : 'remote'} address. '
              'No wake sent. This check does not validate the target’s permission.';
        });
        return;
      }
      final list = await widget.client.targets(configuration());
      if (!mounted) return;
      setState(() {
        targets = list;
        if (!list.any((t) => t.mac == mac)) mac = null;
        message = list.isEmpty
            ? 'Connected. Add the PC to the relay’s Wake-on-LAN address book, then test again.'
            : 'Connected. Choose the saved target for ${widget.profile.name}. No wake packet was sent.';
      });
    } catch (e) {
      if (!mounted) return;
      setState(() {
        targets = null;
        failed = true;
        message = e is FormatException
            ? e.message
            : e is WakeRelayException
            ? e.message
            : 'Could not test the relay. Check Tailscale and try again.';
      });
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  Future<void> save() async {
    if (choice == 'local') {
      final previous = widget.profile.wakeRelay;
      Navigator.pop(
        context,
        WakeRelayEdit(
          previous == null
              ? null
              : WakeRelayBinding(
                  previous.relayId,
                  previous.mac,
                  localOnly: true,
                ),
        ),
      );
      return;
    }
    if (targets == null ||
        (kind != WakeRelayConfig.secureProtocol &&
            (mac == null || !targets!.any((t) => t.mac == mac)))) {
      setState(() {
        failed = true;
        message = kind == WakeRelayConfig.secureProtocol
            ? 'Test the relay connection and enter the PC’s MAC before saving.'
            : 'Test the relay, then choose the PC’s saved target before saving.';
      });
      return;
    }
    setState(() {
      busy = true;
      failed = false;
    });
    try {
      final config = configuration();
      final selectedMac = config.isSecure ? relayMac(targetMac.text) : mac!;
      await widget.store.put(config);
      if (mounted) {
        Navigator.pop(
          context,
          WakeRelayEdit(WakeRelayBinding(config.id, selectedMac)),
        );
      }
    } catch (e) {
      if (mounted) {
        setState(() {
          busy = false;
          failed = true;
          message = e is FormatException
              ? e.message
              : 'Could not save the relay securely. Try again.';
        });
      }
    }
  }

  Future<void> remove() async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: const Text('Remove saved relay?'),
        content: const Text(
          'Its saved credential will be removed from this phone. Every PC using this relay will need a new relay or an explicit local wake route. This does not revoke access on the relay itself.',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const Text('Back'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: const Text('Remove'),
          ),
        ],
      ),
    );
    if (confirmed != true || !mounted) return;
    setState(() => busy = true);
    try {
      final removed = choice;
      await widget.store.remove(removed);
      if (!mounted) return;
      setState(() {
        relays.removeWhere((r) => r.id == removed);
        select('new');
        message =
            'Saved relay removed. Choose a new relay or direct local Wi-Fi for this PC.';
      });
    } catch (_) {
      if (mounted) {
        setState(() {
          failed = true;
          message = 'Could not remove the saved relay securely.';
        });
      }
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  @override
  void dispose() {
    name.dispose();
    address.dispose();
    password.dispose();
    localAddress.dispose();
    credential.dispose();
    targetMac.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => PopScope(
    canPop: !busy,
    child: AlertDialog(
      title: Row(
        children: [
          const Expanded(child: Text('Wake relay')),
          IconButton(
            onPressed: busy ? null : help,
            tooltip: 'Wake relay setup help',
            icon: const Icon(Icons.help_outline),
          ),
        ],
      ),
      scrollable: true,
      insetPadding: const EdgeInsets.symmetric(horizontal: 20, vertical: 12),
      content: SizedBox(
        width: 390,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(
              'Choose how Wake PC sends for ${widget.profile.name}. PC connection preferences are separate.',
            ),
            const SizedBox(height: 16),
            DropdownButtonFormField<String>(
              key: ValueKey('route-$choice-${relays.length}'),
              initialValue: choice,
              isExpanded: true,
              decoration: const InputDecoration(labelText: 'Wake route'),
              items: [
                const DropdownMenuItem(
                  value: 'local',
                  child: Text('Direct local Wi-Fi'),
                ),
                for (final relay in relays)
                  DropdownMenuItem(
                    value: relay.id,
                    child: Text(relay.name, overflow: TextOverflow.ellipsis),
                  ),
                if (choice != 'local' &&
                    choice != 'new' &&
                    !relays.any((r) => r.id == choice))
                  DropdownMenuItem(
                    value: choice,
                    child: const Text('Unavailable saved relay'),
                  ),
                const DropdownMenuItem(
                  value: 'new',
                  child: Text('Add a relay…'),
                ),
              ],
              onChanged: busy
                  ? null
                  : (value) => setState(() => select(value!)),
            ),
            if (choice == 'local') ...[
              const SizedBox(height: 12),
              const Text(
                'Uses the PC’s local Wake-on-LAN settings. Join the PC’s home network before sending. Any existing relay association is retained for later. No relay fallback occurs.',
              ),
            ] else ...[
              const SizedBox(height: 16),
              DropdownButtonFormField<String>(
                key: ValueKey('protocol-$choice-$kind'),
                initialValue: kind,
                isExpanded: true,
                decoration: const InputDecoration(labelText: 'Relay protocol'),
                items: const [
                  DropdownMenuItem(
                    value: WakeRelayConfig.secureProtocol,
                    child: Text(
                      'Secure wake relay (experimental)',
                      overflow: TextOverflow.ellipsis,
                    ),
                  ),
                  DropdownMenuItem(
                    value: WakeRelayConfig.protocol,
                    child: Text(
                      'RecoveryGateway 3.x (legacy)',
                      overflow: TextOverflow.ellipsis,
                    ),
                  ),
                ],
                onChanged: busy || relays.any((r) => r.id == choice)
                    ? null
                    : (value) => setState(() {
                        kind = value!;
                        targets = null;
                        message = null;
                        address.clear();
                        password.clear();
                        credential.clear();
                        localAddress.clear();
                        manualDetails = false;
                        enrollment = null;
                      }),
              ),
              if (kind == WakeRelayConfig.secureProtocol &&
                  choice == 'new') ...[
                const SizedBox(height: 12),
                const Text(
                  'Import access from your trusted relay’s secure dashboard. Its QR or file includes the credential, identity and available addresses.',
                ),
                const SizedBox(height: 8),
                OutlinedButton.icon(
                  onPressed: busy ? null : () => importEnrollment(scan: true),
                  icon: const Icon(Icons.qr_code_scanner),
                  label: const Text('Scan enrollment QR'),
                ),
                OutlinedButton.icon(
                  onPressed: busy ? null : () => importEnrollment(scan: false),
                  icon: const Icon(Icons.file_open_outlined),
                  label: const Text('Import enrollment file'),
                ),
              ],
              if (kind == WakeRelayConfig.secureProtocol && !manualDetails) ...[
                if (enrollment != null) ...[
                  const SizedBox(height: 12),
                  Text('Relay: ${name.text}'),
                  Text(
                    'Local: ${localAddress.text.isEmpty ? 'Not supplied' : localAddress.text}',
                  ),
                  Text(
                    'Remote: ${address.text.isEmpty ? 'Not supplied' : address.text}',
                  ),
                ],
                TextButton(
                  onPressed: busy
                      ? null
                      : () => setState(() => manualDetails = true),
                  child: const Text('Advanced: enter or edit details manually'),
                ),
              ],
              if (kind != WakeRelayConfig.secureProtocol || manualDetails) ...[
                const SizedBox(height: 12),
                TextField(
                  controller: name,
                  enabled: !busy,
                  onChanged: changed,
                  decoration: const InputDecoration(labelText: 'Relay name'),
                  maxLength: 64,
                ),
                const SizedBox(height: 12),
                if (kind == WakeRelayConfig.secureProtocol) ...[
                  TextField(
                    controller: localAddress,
                    enabled: !busy,
                    onChanged: changed,
                    autocorrect: false,
                    enableSuggestions: false,
                    keyboardType: TextInputType.url,
                    decoration: const InputDecoration(
                      labelText: 'Local HTTPS address (optional)',
                      hintText: 'https://192.168.1.20:9443',
                    ),
                  ),
                  const SizedBox(height: 12),
                ],
                TextField(
                  controller: address,
                  enabled: !busy,
                  onChanged: changed,
                  autocorrect: false,
                  enableSuggestions: false,
                  keyboardType: TextInputType.url,
                  decoration: InputDecoration(
                    labelText: kind == WakeRelayConfig.secureProtocol
                        ? 'Remote HTTPS address (optional)'
                        : 'Relay Tailscale address',
                    hintText: kind == WakeRelayConfig.secureProtocol
                        ? 'https://100.80.90.100:9443'
                        : '100.80.90.100 or http://100.80.90.100:80',
                  ),
                ),
                const SizedBox(height: 12),
                TextField(
                  controller: kind == WakeRelayConfig.secureProtocol
                      ? credential
                      : password,
                  enabled: !busy,
                  onChanged: changed,
                  obscureText: true,
                  autocorrect: false,
                  enableSuggestions: false,
                  decoration: InputDecoration(
                    labelText: kind == WakeRelayConfig.secureProtocol
                        ? 'Wake credential JSON'
                        : 'Relay password',
                  ),
                  maxLength: kind == WakeRelayConfig.secureProtocol
                      ? 8192
                      : 256,
                ),
                const SizedBox(height: 12),
                Text(
                  kind == WakeRelayConfig.secureProtocol
                      ? 'Import only from trusted provisioning, such as physical USB enrollment. The credential includes the relay identity and a wake-only token. At least one address is required. Local Wi-Fi works without Tailscale; a remote tailnet address needs Tailscale. Editing a shared relay affects every PC using it.'
                      : 'Connect Tailscale first. This adapter uses HTTP inside the VPN and the relay’s administrator account. Its password is separate from PC pairing. Editing a shared relay affects every PC using it.',
                ),
              ],
              if (kind == WakeRelayConfig.secureProtocol) ...[
                const SizedBox(height: 12),
                TextField(
                  controller: targetMac,
                  enabled: !busy,
                  autocorrect: false,
                  enableSuggestions: false,
                  decoration: const InputDecoration(
                    labelText: 'PC wake adapter MAC address',
                    helperText: 'Must be permitted by this wake credential.',
                  ),
                ),
              ],
              const SizedBox(height: 12),
              OutlinedButton(
                onPressed: busy ? null : test,
                child: Text(
                  kind == WakeRelayConfig.secureProtocol
                      ? 'Test relay connection'
                      : 'Test connection and load targets',
                ),
              ),
              if (targets?.isNotEmpty == true) ...[
                const SizedBox(height: 12),
                DropdownButtonFormField<String>(
                  key: ValueKey('target-$mac-${targets!.length}'),
                  initialValue: mac,
                  isExpanded: true,
                  decoration: const InputDecoration(
                    labelText: 'PC target on relay',
                  ),
                  items: [
                    for (final t in targets!)
                      DropdownMenuItem(
                        value: t.mac,
                        child: Text(
                          '${t.name.isEmpty ? 'Unnamed target' : t.name} · ${t.mac}',
                          overflow: TextOverflow.ellipsis,
                        ),
                      ),
                  ],
                  onChanged: busy
                      ? null
                      : (value) => setState(() => mac = value),
                ),
              ],
            ],
            if (busy)
              const Padding(
                padding: EdgeInsets.only(top: 12),
                child: LinearProgressIndicator(),
              ),
            if (message != null)
              Padding(
                padding: const EdgeInsets.only(top: 12),
                child: Text(
                  message!,
                  style: TextStyle(
                    color: failed ? Theme.of(context).colorScheme.error : null,
                  ),
                ),
              ),
            if (relays.any((r) => r.id == choice))
              TextButton(
                onPressed: busy ? null : remove,
                child: const Text('Remove saved relay'),
              ),
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: busy ? null : () => Navigator.pop(context),
          child: const Text('Back'),
        ),
        FilledButton(onPressed: busy ? null : save, child: const Text('Save')),
      ],
    ),
  );
}

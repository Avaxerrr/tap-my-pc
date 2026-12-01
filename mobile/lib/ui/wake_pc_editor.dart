import 'package:flutter/material.dart';
import 'dart:convert';
import 'package:flutter/services.dart';

import '../connection.dart';
import '../wake_relay.dart';
import '../wake_on_lan.dart';
import '../secure_wake_relay.dart';
import '../wake_relay_enrollment.dart';
import 'wake_relay_enrollment_page.dart';

class WakePcEdit {
  final WakeRelayBinding? binding;
  final WakeOnLanSettings? settings;
  const WakePcEdit(this.binding, this.settings);
}

class WakePcEditor extends StatefulWidget {
  final PcProfile profile;
  final WakeRelayStore store;
  final RecoveryGatewayRelay client;
  final SecureWakeRelay secureClient;
  const WakePcEditor({
    super.key,
    required this.profile,
    this.store = const WakeRelayStore(),
    this.client = const RecoveryGatewayRelay(),
    this.secureClient = const SecureWakeRelay(),
  });
  @override
  State<WakePcEditor> createState() => _WakePcEditorState();
}

class _WakePcEditorState extends State<WakePcEditor> {
  final name = TextEditingController();
  final address = TextEditingController();
  final password = TextEditingController();
  final localAddress = TextEditingController();
  final credential = TextEditingController();
  final targetMac = TextEditingController();
  final destination = TextEditingController();
  final port = TextEditingController();
  bool removeLocal = false;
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
    final local = widget.profile.effectiveWakeOnLan;
    final binding = widget.profile.wakeRelay;
    targetMac.text = binding != null && !binding.localOnly
        ? binding.mac
        : local?.mac ?? binding?.mac ?? '';
    destination.text = local?.destination ?? '255.255.255.255';
    port.text = (local?.port ?? 9).toString();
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
              'Could not read saved wake devices. Close this screen and try again.';
        });
      }
    }
  }

  void select(String value) {
    choice = value;
    final saved = relays.where((r) => r.id == value).firstOrNull;
    manualDetails = false;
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
    try {
      mac = relayMac(targetMac.text);
    } on FormatException {
      mac = null;
    }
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
      final known = targetMac.text.trim().isEmpty
          ? null
          : targetMac.text.trim().toUpperCase();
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
        message = 'Access imported. Check the adapter, then test and save.';
      });
    } catch (error) {
      if (mounted) {
        setState(() {
          failed = true;
          message = error is FormatException
              ? error.message
              : 'Could not import enrollment. Choose the wake device’s JSON file, scan its QR, or enter details manually.';
        });
      }
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  Future<void> openGuides() async {
    try {
      await const MethodChannel(
        'dev.tapmypc/app',
      ).invokeMethod<void>('openWakeGuide');
    } on PlatformException {
      if (mounted) {
        setState(() {
          failed = true;
          message = 'Could not open the Wake PC guide. Try again.';
        });
      }
    } on MissingPluginException {
      if (mounted) {
        setState(() {
          failed = true;
          message = 'Could not open the Wake PC guide. Try again.';
        });
      }
    }
  }

  void help() => showDialog<void>(
    context: context,
    builder: (context) => AlertDialog(
      title: const Text('Wake PC help'),
      scrollable: true,
      contentPadding: const EdgeInsets.fromLTRB(24, 12, 24, 20),
      actionsPadding: const EdgeInsets.fromLTRB(18, 12, 18, 16),
      buttonPadding: const EdgeInsets.symmetric(horizontal: 6, vertical: 4),
      actionsOverflowButtonSpacing: 8,
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          const Text(
            'Choose the PC’s wake-capable adapter and how to send: directly on its home network, or through an always-on wake device. The adapter applies to both methods.\n\n'
            'For a wake device, import access, test its connection, then save. Direct wake needs no connection test. Neither setup action wakes the PC.\n\n'
            'TMP-compatible device uses a wake-only credential. RecoveryGateway uses its dashboard administrator password. Both remain supported.\n\n'
            'Home and remote addresses belong to the wake device. Supply either or both. A remote Tailscale address needs Tailscale on the phone.\n\n'
            'A saved wake device’s type is fixed; add a new wake device to change it. Removing it from TMP does not revoke access on the wake device.\n\n'
            'The TMP-compatible interface is still a draft. Other devices need software implementing its protocol.',
          ),
          const SizedBox(height: 12),
          TextButton.icon(
            onPressed: openGuides,
            icon: const Icon(Icons.open_in_new),
            label: const Text('Wake PC setup guide'),
          ),
          const Text(
            'Includes setup steps and device compatibility requirements.',
            style: TextStyle(fontSize: 12),
          ),
        ],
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
        'Give the wake device a name of up to 64 characters.',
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
        'Enter the wake device administrator password (up to 256 characters).',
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
      message = 'Connecting to wake device…';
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
            ? 'Connected. Add the PC to the wake device’s Wake-on-LAN address book, then test again.'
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
            : 'Could not test the wake device. Check Tailscale and try again.';
      });
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  WakeOnLanSettings? localSettings() {
    if (removeLocal && targetMac.text.trim().isEmpty) return null;
    final value = WakeOnLanSettings.parse(
      targetMac.text,
      destination.text,
      port.text,
    );
    return value == widget.profile.automaticWakeOnLan ? null : value;
  }

  void resetLocal() => setState(() {
    final automatic = widget.profile.automaticWakeOnLan;
    targetMac.text = automatic?.mac ?? '';
    destination.text = automatic?.destination ?? '255.255.255.255';
    port.text = (automatic?.port ?? 9).toString();
    removeLocal = automatic == null;
    targets = null;
    message = automatic == null
        ? 'Local wake settings cleared. Save to apply.'
        : 'Detected adapter selected. Save to apply.';
    failed = false;
  });

  Future<void> save() async {
    if (choice == 'local') {
      try {
        final settings = localSettings();
        final previous = widget.profile.wakeRelay;
        Navigator.pop(
          context,
          WakePcEdit(
            previous == null
                ? null
                : WakeRelayBinding(
                    previous.relayId,
                    targetMac.text.trim().isEmpty
                        ? previous.mac
                        : relayMac(targetMac.text),
                    localOnly: true,
                  ),
            settings,
          ),
        );
      } on FormatException catch (error) {
        setState(() {
          failed = true;
          message = error.message;
        });
      }
      return;
    }
    if (targets == null ||
        (kind != WakeRelayConfig.secureProtocol &&
            (mac == null || !targets!.any((t) => t.mac == mac)))) {
      setState(() {
        failed = true;
        message = kind == WakeRelayConfig.secureProtocol
            ? 'Test the wake device connection and enter the PC’s MAC before saving.'
            : 'Test the wake device, then choose the PC’s saved target before saving.';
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
      final settings = localSettings();
      await widget.store.put(config);
      if (mounted) {
        Navigator.pop(
          context,
          WakePcEdit(WakeRelayBinding(config.id, selectedMac), settings),
        );
      }
    } catch (e) {
      if (mounted) {
        setState(() {
          busy = false;
          failed = true;
          message = e is FormatException
              ? e.message
              : 'Could not save the wake device securely. Try again.';
        });
      }
    }
  }

  Future<void> remove() async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: const Text('Remove saved wake device?'),
        content: const Text(
          'Its saved credential will be removed from this phone. Every PC using this wake device will need a new wake device or an explicit local wake route. This does not revoke access on the wake device itself.',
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
            'Saved wake device removed. Choose a new wake device or direct local Wi-Fi for this PC.';
      });
    } catch (_) {
      if (mounted) {
        setState(() {
          failed = true;
          message = 'Could not remove the saved wake device securely.';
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
    destination.dispose();
    port.dispose();
    super.dispose();
  }

  Widget step(String number, String title) => Padding(
    padding: const EdgeInsets.only(top: 20, bottom: 12),
    child: Row(
      children: [
        CircleAvatar(
          radius: 13,
          backgroundColor: Theme.of(context).colorScheme.primaryContainer,
          child: Text(number, style: Theme.of(context).textTheme.labelMedium),
        ),
        const SizedBox(width: 10),
        Expanded(
          child: Text(title, style: Theme.of(context).textTheme.titleSmall),
        ),
      ],
    ),
  );

  Widget note(
    String text, {
    IconData icon = Icons.info_outline,
    bool error = false,
  }) => Container(
    padding: const EdgeInsets.all(12),
    decoration: BoxDecoration(
      color: error
          ? Theme.of(context).colorScheme.errorContainer
          : Theme.of(context).colorScheme.surfaceContainerHighest,
      borderRadius: BorderRadius.circular(12),
    ),
    child: Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Icon(
          icon,
          size: 18,
          color: error ? Theme.of(context).colorScheme.onErrorContainer : null,
        ),
        const SizedBox(width: 10),
        Expanded(
          child: Text(
            text,
            style: Theme.of(context).textTheme.bodySmall?.copyWith(
              color: error
                  ? Theme.of(context).colorScheme.onErrorContainer
                  : null,
            ),
          ),
        ),
      ],
    ),
  );

  @override
  Widget build(BuildContext context) => PopScope(
    canPop: !busy,
    child: AlertDialog(
      title: Row(
        children: [
          const Expanded(child: Text('Wake PC')),
          IconButton(
            onPressed: busy ? null : help,
            tooltip: 'Wake PC setup help',
            icon: const Icon(Icons.help_outline),
          ),
        ],
      ),
      scrollable: true,
      contentPadding: const EdgeInsets.fromLTRB(24, 12, 24, 20),
      actionsPadding: const EdgeInsets.fromLTRB(18, 12, 18, 16),
      buttonPadding: const EdgeInsets.symmetric(horizontal: 6, vertical: 4),
      actionsOverflowButtonSpacing: 8,
      insetPadding: const EdgeInsets.symmetric(horizontal: 20, vertical: 12),
      content: SizedBox(
        width: 390,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text('Set up waking for ${widget.profile.name}.'),
            step('1', 'PC adapter'),
            TextField(
              controller: targetMac,
              enabled: !busy,
              autocorrect: false,
              enableSuggestions: false,
              onChanged: (_) => setState(() {
                removeLocal = false;
                message = null;
                try {
                  final value = relayMac(targetMac.text);
                  mac = targets?.any((t) => t.mac == value) == true
                      ? value
                      : null;
                } on FormatException {
                  mac = null;
                }
              }),
              decoration: const InputDecoration(
                labelText: 'PC wake adapter MAC address',
                helperText: 'Used by either sending method.',
                helperMaxLines: 2,
              ),
            ),
            step('2', 'Send wake using'),
            DropdownButtonFormField<String>(
              key: ValueKey('route-$choice-${relays.length}'),
              initialValue: choice,
              isExpanded: true,
              decoration: const InputDecoration(labelText: 'Send wake using'),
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
                    child: const Text('Unavailable wake device'),
                  ),
                const DropdownMenuItem(
                  value: 'new',
                  child: Text('Add a wake device…'),
                ),
              ],
              onChanged: busy
                  ? null
                  : (value) => setState(() => select(value!)),
            ),
            if (choice == 'local') ...[
              const SizedBox(height: 12),
              const Text('Sends directly on the PC’s home network.'),
              const SizedBox(height: 8),
              ExpansionTile(
                tilePadding: EdgeInsets.zero,
                shape: const Border(),
                collapsedShape: const Border(),
                childrenPadding: const EdgeInsets.only(top: 12, bottom: 12),
                title: const Text('Local network details'),
                children: [
                  TextField(
                    controller: destination,
                    enabled: !busy,
                    onChanged: changed,
                    keyboardType: TextInputType.url,
                    decoration: const InputDecoration(
                      labelText: 'Destination IPv4',
                    ),
                  ),
                  const SizedBox(height: 16),
                  TextField(
                    controller: port,
                    enabled: !busy,
                    onChanged: changed,
                    keyboardType: TextInputType.number,
                    decoration: const InputDecoration(labelText: 'UDP port'),
                  ),
                  if (widget.profile.wakeOnLan != null)
                    TextButton(
                      onPressed: busy ? null : resetLocal,
                      child: Text(
                        widget.profile.automaticWakeOnLan != null
                            ? 'Use automatic'
                            : 'Remove local settings',
                      ),
                    ),
                ],
              ),
            ] else ...[
              const SizedBox(height: 16),
              if (relays.any((r) => r.id == choice))
                Text(
                  kind == WakeRelayConfig.secureProtocol
                      ? 'TMP-compatible device'
                      : 'RecoveryGateway',
                  style: Theme.of(context).textTheme.bodySmall,
                )
              else
                DropdownButtonFormField<String>(
                  key: ValueKey('protocol-$choice-$kind'),
                  initialValue: kind,
                  isExpanded: true,
                  decoration: InputDecoration(
                    labelText: 'Compatibility type',
                    helperText: kind == WakeRelayConfig.secureProtocol
                        ? 'Uses a separate wake credential.'
                        : 'Uses the dashboard administrator password.',
                    helperMaxLines: 3,
                  ),
                  items: const [
                    DropdownMenuItem(
                      value: WakeRelayConfig.secureProtocol,
                      child: Text(
                        'TMP-compatible device',
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                    DropdownMenuItem(
                      value: WakeRelayConfig.protocol,
                      child: Text(
                        'RecoveryGateway',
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
              if (kind == WakeRelayConfig.secureProtocol)
                step('3', choice == 'new' ? 'Import access' : 'Wake access'),
              if (kind == WakeRelayConfig.secureProtocol &&
                  choice == 'new') ...[
                const Text('Use the QR or file from your wake device.'),
                const SizedBox(height: 8),
                OutlinedButton.icon(
                  onPressed: busy ? null : () => importEnrollment(scan: true),
                  icon: const Icon(Icons.qr_code_scanner),
                  label: const Text('Scan enrollment QR'),
                ),
                const SizedBox(height: 12),
                OutlinedButton.icon(
                  onPressed: busy ? null : () => importEnrollment(scan: false),
                  icon: const Icon(Icons.file_open_outlined),
                  label: const Text('Import enrollment file'),
                ),
                const SizedBox(height: 8),
              ],
              if (kind == WakeRelayConfig.secureProtocol && !manualDetails) ...[
                if (enrollment != null ||
                    relays.any((r) => r.id == choice)) ...[
                  const SizedBox(height: 12),
                  Text(
                    enrollment != null
                        ? 'Access imported: ${name.text}'
                        : 'Credential saved',
                  ),
                ],
                TextButton(
                  onPressed: busy
                      ? null
                      : () => setState(() => manualDetails = true),
                  child: const Text('Advanced details'),
                ),
              ],
              if (kind != WakeRelayConfig.secureProtocol || manualDetails) ...[
                const SizedBox(height: 12),
                if (kind == WakeRelayConfig.secureProtocol)
                  const Text(
                    'Wake device addresses: supply at least one. Shared device edits affect all linked PCs.',
                  ),
                const SizedBox(height: 12),
                TextField(
                  controller: name,
                  enabled: !busy,
                  onChanged: changed,
                  decoration: const InputDecoration(
                    labelText: 'Wake device name',
                    hintText: 'Home wake device',
                    helperMaxLines: 2,
                  ),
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
                      labelText: 'Home-network address',
                      hintText: 'https://192.168.1.20:9443',
                      helperText: 'Optional if a remote address is supplied.',
                      helperMaxLines: 3,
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
                        ? 'Remote address'
                        : 'Tailscale address',
                    hintText: kind == WakeRelayConfig.secureProtocol
                        ? 'https://100.80.90.100:9443'
                        : '100.80.90.100 or http://100.80.90.100:80',
                    helperText: kind == WakeRelayConfig.secureProtocol
                        ? 'Optional. For example, the wake device’s Tailscale address.'
                        : 'Requires Tailscale on your phone.',
                    helperMaxLines: 3,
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
                        : 'Dashboard administrator password',
                    helperText: kind == WakeRelayConfig.secureProtocol
                        ? 'Filled by QR/file import.'
                        : 'Separate from PC pairing.',
                    helperMaxLines: 3,
                  ),
                  maxLength: kind == WakeRelayConfig.secureProtocol
                      ? 8192
                      : 256,
                ),
                const SizedBox(height: 12),
                if (kind == WakeRelayConfig.secureProtocol)
                  TextButton(
                    onPressed: busy
                        ? null
                        : () => setState(() => manualDetails = false),
                    child: const Text('Hide advanced details'),
                  ),
              ],
              const SizedBox(height: 16),
              OutlinedButton.icon(
                icon: const Icon(Icons.wifi_tethering),
                onPressed: busy ? null : test,
                label: Text(
                  kind == WakeRelayConfig.secureProtocol
                      ? 'Test wake device'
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
                    labelText: 'PC target on wake device',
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
                      : (value) => setState(() {
                          mac = value;
                          targetMac.text = value!;
                        }),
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
                child: Semantics(
                  liveRegion: true,
                  child: note(
                    message!,
                    icon: failed ? Icons.error_outline : Icons.info_outline,
                    error: failed,
                  ),
                ),
              ),
            TextButton.icon(
              onPressed: busy ? null : openGuides,
              icon: const Icon(Icons.open_in_new, size: 16),
              label: const Text('Wake PC setup guide'),
            ),
            if (relays.any((r) => r.id == choice))
              TextButton(
                onPressed: busy ? null : remove,
                child: const Text('Remove saved wake device'),
              ),
          ],
        ),
      ),
      actions: [
        SizedBox(
          width: 390,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              const Divider(height: 1),
              Padding(
                padding: const EdgeInsets.only(top: 16),
                child: OverflowBar(
                  alignment: MainAxisAlignment.end,
                  spacing: 12,
                  overflowSpacing: 8,
                  children: [
                    TextButton(
                      onPressed: busy ? null : () => Navigator.pop(context),
                      child: const Text('Back'),
                    ),
                    FilledButton(
                      onPressed: busy ? null : save,
                      child: const Text('Save'),
                    ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ],
    ),
  );
}

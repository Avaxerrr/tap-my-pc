import 'package:flutter/material.dart';

import '../connection.dart';
import '../wake_relay.dart';

class WakeRelayEdit {
  final WakeRelayBinding? binding;
  const WakeRelayEdit(this.binding);
}

class WakeRelayEditor extends StatefulWidget {
  final PcProfile profile;
  final WakeRelayStore store;
  final RecoveryGatewayRelay client;
  const WakeRelayEditor({
    super.key,
    required this.profile,
    this.store = const WakeRelayStore(),
    this.client = const RecoveryGatewayRelay(),
  });
  @override
  State<WakeRelayEditor> createState() => _WakeRelayEditorState();
}

class _WakeRelayEditorState extends State<WakeRelayEditor> {
  final name = TextEditingController();
  final address = TextEditingController();
  final password = TextEditingController();
  final newId = WakeRelayConfig.newId();
  List<WakeRelayConfig> relays = [];
  List<RelayTarget>? targets;
  late String choice = widget.profile.wakeRelay?.relayId ?? 'local';
  String? mac;
  String? message;
  bool busy = true, failed = false;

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
    name.text = saved?.name ?? '';
    address.text = saved?.endpoint ?? '';
    password.text = saved?.password ?? '';
    targets = null;
    mac = widget.profile.wakeRelay?.relayId == value
        ? widget.profile.wakeRelay?.mac
        : null;
    message = null;
    failed = false;
  }

  void changed(String _) => setState(() {
    targets = null;
    message = null;
  });
  WakeRelayConfig configuration() {
    if (name.text.trim().isEmpty || name.text.trim().length > 64) {
      throw const FormatException(
        'Give the relay a name of up to 64 characters.',
      );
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
      Navigator.pop(context, const WakeRelayEdit(null));
      return;
    }
    if (targets == null || mac == null || !targets!.any((t) => t.mac == mac)) {
      setState(() {
        failed = true;
        message =
            'Test the relay, then choose the PC’s saved target before saving.';
      });
      return;
    }
    setState(() {
      busy = true;
      failed = false;
    });
    try {
      final config = configuration();
      await widget.store.put(config);
      if (mounted) {
        Navigator.pop(
          context,
          WakeRelayEdit(WakeRelayBinding(config.id, mac!)),
        );
      }
    } catch (_) {
      if (mounted) {
        setState(() {
          busy = false;
          failed = true;
          message = 'Could not save the relay securely. Try again.';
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
          'Its saved password will be removed from this phone. Every PC using this relay will need a new relay or an explicit local wake route. This does not revoke access on the relay itself.',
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
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => PopScope(
    canPop: !busy,
    child: AlertDialog(
      title: const Text('Wake relay'),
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
                'Uses the PC’s local Wake-on-LAN settings. Join the PC’s home network before sending. No relay fallback occurs.',
              ),
            ] else ...[
              const SizedBox(height: 16),
              const Text('Protocol: RecoveryGateway 3.x compatible'),
              const SizedBox(height: 12),
              TextField(
                controller: name,
                enabled: !busy,
                onChanged: changed,
                decoration: const InputDecoration(labelText: 'Relay name'),
                maxLength: 64,
              ),
              const SizedBox(height: 12),
              TextField(
                controller: address,
                enabled: !busy,
                onChanged: changed,
                autocorrect: false,
                enableSuggestions: false,
                keyboardType: TextInputType.url,
                decoration: const InputDecoration(
                  labelText: 'Relay Tailscale address',
                  hintText: '100.80.90.100 or http://100.80.90.100:80',
                ),
              ),
              const SizedBox(height: 12),
              TextField(
                controller: password,
                enabled: !busy,
                onChanged: changed,
                obscureText: true,
                autocorrect: false,
                enableSuggestions: false,
                decoration: const InputDecoration(labelText: 'Relay password'),
                maxLength: 256,
              ),
              const SizedBox(height: 12),
              const Text(
                'Connect Tailscale first. This adapter uses HTTP inside the VPN and the relay’s administrator account. Its password is separate from PC pairing. Editing a shared relay affects every PC using it.',
              ),
              const SizedBox(height: 12),
              OutlinedButton(
                onPressed: busy ? null : test,
                child: const Text('Test connection and load targets'),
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

import 'dart:async';
import 'dart:io';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import '../connection_diagnostics.dart';
import 'widgets.dart';

class ConnectionDiagnosticsTile extends StatelessWidget {
  const ConnectionDiagnosticsTile({super.key});
  @override
  Widget build(BuildContext context) => ExpansionTile(
    title: const Text('Advanced'),
    children: [
      ListTile(
        leading: const Icon(Icons.article_outlined),
        title: const Text('Connection diagnostics'),
        trailing: const Icon(Icons.chevron_right),
        onTap: () => showAppSheet<void>(
          context,
          title: 'Connection diagnostics',
          child: const _DiagnosticsPanel(),
        ),
      ),
    ],
  );
}

class _DiagnosticsPanel extends StatefulWidget {
  const _DiagnosticsPanel();
  @override
  State<_DiagnosticsPanel> createState() => _DiagnosticsState();
}

class _DiagnosticsState extends State<_DiagnosticsPanel>
    with WidgetsBindingObserver {
  String report = ConnectionDiagnostics.report();
  Timer? expiry, live;
  final eventsScroll = ScrollController();
  bool selecting = false, reading = false, foreground = true;

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    foreground = state == AppLifecycleState.resumed;
  }

  void updateLive() {
    if (!foreground) return;
    final paused =
        selecting || (eventsScroll.hasClients && eventsScroll.offset > 1);
    final next = paused ? report : ConnectionDiagnostics.report();
    if (paused != reading || next != report) {
      setState(() {
        reading = paused;
        report = next;
      });
    }
  }

  @override
  void initState() {
    super.initState();
    scheduleExpiry();
    WidgetsBinding.instance.addObserver(this);
    live = Timer.periodic(const Duration(seconds: 1), (_) => updateLive());
  }

  void scheduleExpiry() {
    expiry?.cancel();
    if (ConnectionDiagnostics.verbose) {
      expiry = Timer(
        ConnectionDiagnostics.until!.difference(DateTime.now()),
        () => setState(() {}),
      );
    }
  }

  @override
  void dispose() {
    expiry?.cancel();
    live?.cancel();
    WidgetsBinding.instance.removeObserver(this);
    eventsScroll.dispose();
    super.dispose();
  }

  void clear() {
    var feedback = 'Logs cleared. New connection events will appear here.';
    try {
      ConnectionDiagnostics.clear();
      setState(() => report = ConnectionDiagnostics.report());
    } on FileSystemException {
      feedback = 'Could not clear logs. Try again.';
    }
    ScaffoldMessenger.of(
      context,
    ).showSnackBar(SnackBar(content: Text(feedback)));
  }

  Future<void> copy() async {
    var feedback = 'Diagnostics copied.';
    try {
      await Clipboard.setData(
        ClipboardData(text: ConnectionDiagnostics.report()),
      );
    } on PlatformException {
      feedback = 'Could not copy diagnostics.';
    }
    if (mounted) {
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text(feedback)));
    }
  }

  @override
  Widget build(BuildContext context) {
    final active = ConnectionDiagnostics.verbose;
    final until = ConnectionDiagnostics.until;
    final theme = Theme.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        SwitchListTile.adaptive(
          contentPadding: EdgeInsets.zero,
          title: const Text('Verbose logging'),
          subtitle: Text(
            active && until != null
                ? 'Active until ${TimeOfDay.fromDateTime(until).format(context)}'
                : 'Capture connection attempts for 15 minutes',
          ),
          value: active,
          onChanged: (enable) {
            ConnectionDiagnostics.until = enable
                ? DateTime.now().add(const Duration(minutes: 15))
                : null;
            ConnectionDiagnostics.record(
              'Logging',
              enable ? 'Verbose enabled for 15 minutes' : 'Verbose stopped',
            );
            scheduleExpiry();
            setState(() => report = ConnectionDiagnostics.report());
          },
        ),
        const Text(
          'Compare request IDs and UTC timestamps with the PC log. No matching PC event can mean the attempt failed before HTTP reached it. Router or guest Wi-Fi settings can block devices from reaching each other; the address, firewall and VPN can also affect access. Logs contain network addresses.',
        ),
        const Divider(),
        Text(
          reading
              ? 'Paused while reading · return to the top and deselect to resume'
              : 'Live · updates every second',
          style: theme.textTheme.bodySmall,
        ),
        Row(
          children: [
            Expanded(
              child: Text('Recent events', style: theme.textTheme.titleSmall),
            ),
            IconButton(
              tooltip: 'Refresh events',
              icon: const Icon(Icons.refresh),
              onPressed: () =>
                  setState(() => report = ConnectionDiagnostics.report()),
            ),
            IconButton(
              tooltip: 'Copy diagnostics',
              icon: const Icon(Icons.copy_outlined),
              onPressed: copy,
            ),
            IconButton(
              tooltip: 'Clear logs',
              icon: const Icon(Icons.delete_outline),
              onPressed: clear,
            ),
          ],
        ),
        Container(
          height: 220,
          padding: const EdgeInsets.all(12),
          decoration: BoxDecoration(
            color: theme.colorScheme.surfaceContainerHighest,
            borderRadius: BorderRadius.circular(8),
          ),
          child: SingleChildScrollView(
            controller: eventsScroll,
            child: SelectableText(
              report.trimRight().split('\n').reversed.join('\n\n'),
              onSelectionChanged: (selection, _) =>
                  selecting = !selection.isCollapsed,
              style: theme.textTheme.bodySmall?.copyWith(
                fontFamily: 'monospace',
              ),
            ),
          ),
        ),
      ],
    );
  }
}

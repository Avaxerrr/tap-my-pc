import 'dart:async';

import 'package:flutter/material.dart';
import 'package:mobile_scanner/mobile_scanner.dart';

import '../wake_relay_enrollment.dart';

class ScanWakeRelayPage extends StatefulWidget {
  const ScanWakeRelayPage({super.key});
  @override
  State<ScanWakeRelayPage> createState() => _ScanWakeRelayPageState();
}

class _ScanWakeRelayPageState extends State<ScanWakeRelayPage>
    with WidgetsBindingObserver {
  final controller = MobileScannerController(formats: [BarcodeFormat.qrCode]);
  bool handled = false;
  String hint =
      'Scan an enrollment QR directly from your trusted relay’s secure dashboard. It contains a secret wake token.';
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (handled || !controller.value.hasCameraPermission) return;
    if (state == AppLifecycleState.resumed) {
      unawaited(controller.start());
    } else if (state == AppLifecycleState.inactive ||
        state == AppLifecycleState.paused) {
      unawaited(controller.stop());
    }
  }

  void detected(BarcodeCapture capture) {
    if (handled) return;
    for (final code in capture.barcodes) {
      final raw = code.rawValue;
      if (raw == null) continue;
      try {
        final enrollment = WakeRelayEnrollment.parse(raw);
        handled = true;
        unawaited(controller.stop());
        Navigator.pop(context, enrollment);
        return;
      } on FormatException {
        setState(
          () => hint =
              'This is not a supported relay enrollment QR. Use Wake access on the relay dashboard.',
        );
      }
    }
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: const Text('Scan relay enrollment')),
    body: Column(
      children: [
        Expanded(
          child: MobileScanner(
            controller: controller,
            onDetect: detected,
            errorBuilder: (_, _) => const Center(
              child: Padding(
                padding: EdgeInsets.all(24),
                child: Text(
                  'Camera unavailable. Allow camera access in Android settings, or go back and import the enrollment file.',
                ),
              ),
            ),
          ),
        ),
        SafeArea(
          top: false,
          child: Padding(padding: const EdgeInsets.all(24), child: Text(hint)),
        ),
      ],
    ),
  );
  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    unawaited(controller.dispose());
    super.dispose();
  }
}

/// Review stays offline; a separate explicit connection test precedes saving.
Future<String?> reviewRelayEnrollment(
  BuildContext context,
  WakeRelayEnrollment enrollment, {
  required String pcName,
  required String? knownMac,
}) async {
  String? selected = enrollment.macs.contains(knownMac) ? knownMac : null;
  if (enrollment.macs.isEmpty) selected = knownMac;
  return showDialog<String>(
    context: context,
    builder: (context) => StatefulBuilder(
      builder: (context, setState) => AlertDialog(
        title: const Text('Review relay enrollment'),
        scrollable: true,
        content: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          mainAxisSize: MainAxisSize.min,
          children: [
            Text('Relay: ${enrollment.name}'),
            const SizedBox(height: 12),
            Text('Selected PC: $pcName'),
            Text(
              'Local: ${enrollment.localEndpoint.isEmpty ? 'Enter manually afterward' : enrollment.localEndpoint}',
            ),
            Text(
              'Remote: ${enrollment.remoteEndpoint.isEmpty ? 'Not supplied' : enrollment.remoteEndpoint}',
            ),
            const SizedBox(height: 12),
            if (enrollment.macs.isNotEmpty)
              DropdownButtonFormField<String>(
                initialValue: selected,
                isExpanded: true,
                decoration: const InputDecoration(
                  labelText: 'Wake adapter for this PC',
                ),
                items: enrollment.macs
                    .map((m) => DropdownMenuItem(value: m, child: Text(m)))
                    .toList(),
                onChanged: (v) => setState(() => selected = v),
              )
            else
              Text('Wake adapter: ${knownMac ?? 'Enter manually afterward'}'),
            if (knownMac != null &&
                enrollment.macs.isNotEmpty &&
                !enrollment.macs.contains(knownMac))
              Text(
                'The PC’s saved adapter $knownMac is absent from this enrollment. Only choose a different MAC if you have verified it belongs to this PC.',
                style: TextStyle(color: Theme.of(context).colorScheme.error),
              ),
            const SizedBox(height: 12),
            const Text(
              'Import only from your trusted relay. The connection test will verify its enrolled identity before sending the token. Importing does not send a wake request or save this profile.',
            ),
            ExpansionTile(
              title: const Text('Relay identity'),
              children: [
                SelectableText(enrollment.relayIdentity),
                SelectableText(enrollment.spki),
              ],
            ),
          ],
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: enrollment.macs.isNotEmpty && selected == null
                ? null
                : () => Navigator.pop(context, selected ?? ''),
            child: const Text('Use enrollment'),
          ),
        ],
      ),
    ),
  );
}

import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:tapmypc_mobile/connection.dart';
import 'package:tapmypc_mobile/ui/wake_relay_editor.dart';
import 'package:tapmypc_mobile/wake_relay.dart';

class TestRelay extends RecoveryGatewayRelay {
  int tests = 0;
  @override
  Future<List<RelayTarget>> targets(WakeRelayConfig config) async {
    tests++;
    return const [RelayTarget('Desktop', '02:10:20:30:40:50')];
  }
}

void main() {
  const pc = PcProfile(
    'Home desktop',
    'https://192.168.1.10:45831',
    'pin',
    'pc-token',
  );
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  testWidgets(
    'relay settings require a successful non-waking test and explicit target',
    (tester) async {
      tester.view.physicalSize = const Size(360, 720);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final client = TestRelay();
      WakeRelayEdit? result;
      await tester.pumpWidget(
        MaterialApp(
          home: Builder(
            builder: (context) => Scaffold(
              body: TextButton(
                onPressed: () async {
                  result = await showDialog<WakeRelayEdit>(
                    context: context,
                    builder: (_) =>
                        WakeRelayEditor(profile: pc, client: client),
                  );
                },
                child: const Text('Open'),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('Open'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Direct local Wi-Fi'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Add a relay…').last);
      await tester.pumpAndSettle();
      await tester.enterText(
        find.widgetWithText(TextField, 'Relay name'),
        'Helper',
      );
      await tester.enterText(
        find.widgetWithText(TextField, 'Relay Tailscale address'),
        '100.80.90.100',
      );
      await tester.enterText(
        find.widgetWithText(TextField, 'Relay password'),
        'test-password',
      );
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();
      expect(
        find.textContaining('Test the relay, then choose'),
        findsOneWidget,
      );
      await tester.ensureVisible(find.text('Test connection and load targets'));
      await tester.tap(find.text('Test connection and load targets'));
      await tester.pumpAndSettle();
      expect(client.tests, 1);
      expect(find.textContaining('No wake packet was sent.'), findsOneWidget);
      await tester.ensureVisible(find.text('PC target on relay'));
      await tester.tap(find.byType(DropdownButtonFormField<String>).last);
      await tester.pumpAndSettle();
      await tester.tap(find.textContaining('Desktop · 02:10:20:30:40:50').last);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();
      expect(result!.binding!.mac, '02:10:20:30:40:50');
      final stored = (await const WakeRelayStore().load()).single;
      expect(stored.id, result!.binding!.relayId);
      expect(stored.endpoint, 'http://100.80.90.100');
    },
  );
}

import 'dart:convert';
import 'dart:async';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:tapmypc_mobile/connection.dart';
import 'package:tapmypc_mobile/ui/wake_relay_editor.dart';
import 'package:tapmypc_mobile/wake_relay.dart';
import 'package:tapmypc_mobile/secure_wake_relay.dart';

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
    'pending file import locks route changes and releases on cancel or error',
    (tester) async {
      const channel = MethodChannel('dev.tapmypc/relay_enrollment');
      var pending = Completer<String?>();
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, (_) => pending.future);
      addTearDown(
        () => TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
            .setMockMethodCallHandler(channel, null),
      );
      await tester.pumpWidget(
        MaterialApp(
          home: Builder(
            builder: (context) => TextButton(
              onPressed: () => showDialog<WakeRelayEdit>(
                context: context,
                builder: (_) => const WakeRelayEditor(profile: pc),
              ),
              child: const Text('Open'),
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
      await tester.ensureVisible(find.text('Import enrollment file'));
      await tester.tap(find.text('Import enrollment file'));
      await tester.pump();
      for (final dropdown in tester.widgetList<DropdownButtonFormField<String>>(
        find.byType(DropdownButtonFormField<String>),
      )) {
        expect(
          dropdown.onChanged,
          isNull,
          reason:
              'A slow provider must not allow retargeting the pending import',
        );
      }
      expect(
        tester
            .widget<FilledButton>(find.widgetWithText(FilledButton, 'Save'))
            .onPressed,
        isNull,
      );
      expect(await const WakeRelayStore().load(), isEmpty);
      pending.complete(null);
      await tester.pumpAndSettle();
      expect(
        tester
            .widget<DropdownButtonFormField<String>>(
              find.byType(DropdownButtonFormField<String>).first,
            )
            .onChanged,
        isNotNull,
      );
      expect(await const WakeRelayStore().load(), isEmpty);
      pending = Completer<String?>();
      await tester.ensureVisible(find.text('Import enrollment file'));
      await tester.tap(find.text('Import enrollment file'));
      await tester.pump();
      pending.completeError(
        PlatformException(code: 'read', message: 'fixture failure'),
      );
      await tester.pumpAndSettle();
      expect(
        find.textContaining('Could not import enrollment.'),
        findsOneWidget,
      );
      expect(
        tester
            .widget<DropdownButtonFormField<String>>(
              find.byType(DropdownButtonFormField<String>).first,
            )
            .onChanged,
        isNotNull,
      );
      expect(await const WakeRelayStore().load(), isEmpty);
    },
  );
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
      await tester.ensureVisible(find.text('Secure wake relay (experimental)'));
      await tester.tap(find.text('Secure wake relay (experimental)'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('RecoveryGateway 3.x (legacy)').last);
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
  testWidgets('secure relay saves manual target without address-book support', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(360, 720);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    var checks = 0;
    WakeRelayEdit? result;
    final client = SecureWakeRelay(
      request: (c, e, l, b) async {
        checks++;
        expect(b, isNull);
        return RelayReply(
          200,
          jsonEncode({
            'protocol': 'wake-relay',
            'major': 1,
            'revision': '1-draft.1',
            'relay_id': 'independent',
            'features': [],
            'target_types': ['mac'],
            'max_packet_burst': 3,
          }),
        );
      },
    );
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => Scaffold(
            body: TextButton(
              onPressed: () async {
                result = await showDialog<WakeRelayEdit>(
                  context: context,
                  builder: (_) =>
                      WakeRelayEditor(profile: pc, secureClient: client),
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
    await tester.ensureVisible(
      find.text('Advanced: enter or edit details manually'),
    );
    await tester.tap(find.text('Advanced: enter or edit details manually'));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.widgetWithText(TextField, 'Relay name'),
      'Independent',
    );
    await tester.enterText(
      find.widgetWithText(TextField, 'Local HTTPS address (optional)'),
      'https://192.168.1.20:9443',
    );
    await tester.enterText(
      find.widgetWithText(TextField, 'Wake credential JSON'),
      jsonEncode({
        'relay_id': 'independent',
        'spki_sha256': 'b' * 64,
        'token': 'a' * 64,
      }),
    );
    await tester.enterText(
      find.widgetWithText(TextField, 'PC wake adapter MAC address'),
      '02:10:20:30:40:50',
    );
    await tester.ensureVisible(find.text('Test relay connection'));
    await tester.tap(find.text('Test relay connection'));
    await tester.pumpAndSettle();
    expect(checks, 1);
    expect(find.textContaining('does not validate'), findsOneWidget);
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(result!.binding!.mac, '02:10:20:30:40:50');
    final saved = (await const WakeRelayStore().load()).single;
    expect(saved.isSecure, true);
    expect(saved.password, isEmpty);
    expect(saved.token, 'a' * 64);
  });
  testWidgets('choosing local only preserves the saved association', (
    tester,
  ) async {
    const configured = PcProfile(
      'PC',
      'https://192.168.1.10',
      'pin',
      'token',
      wakeRelay: WakeRelayBinding('saved', '02:10:20:30:40:50'),
    );
    await const WakeRelayStore().put(
      const WakeRelayConfig(
        id: 'saved',
        name: 'Helper',
        endpoint: 'http://100.80.90.100',
        password: 'password',
      ),
    );
    WakeRelayEdit? result;
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => Scaffold(
            body: TextButton(
              onPressed: () async {
                result = await showDialog<WakeRelayEdit>(
                  context: context,
                  builder: (_) => const WakeRelayEditor(profile: configured),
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
    await tester.tap(find.byType(DropdownButtonFormField<String>).first);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Direct local Wi-Fi').last);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(result!.binding!.localOnly, true);
    expect(result!.binding!.relayId, 'saved');
    expect((await const WakeRelayStore().load()).single.password, 'password');
  });
  testWidgets(
    'file import requires review and preflight before secure storage',
    (tester) async {
      const channel = MethodChannel('dev.tapmypc/relay_enrollment');
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(
            channel,
            (call) async => jsonEncode({
              'format': 'wake-relay-enrollment-1-experimental',
              'revision': '1-draft.1',
              'name': 'Imported helper',
              'relay_id': 'helper-identity',
              'spki_sha256': 'a' * 64,
              'token': 'b' * 64,
              'local_endpoint': 'https://192.168.1.20:9443',
              'macs': ['02:10:20:30:40:50'],
            }),
          );
      addTearDown(
        () => TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
            .setMockMethodCallHandler(channel, null),
      );
      var checks = 0;
      final client = SecureWakeRelay(
        request: (config, endpoint, local, body) async {
          checks++;
          expect(local, true);
          expect(body, isNull);
          return RelayReply(
            200,
            jsonEncode({
              'protocol': 'wake-relay',
              'major': 1,
              'revision': '1-draft.1',
              'relay_id': config.relayIdentity,
              'features': [],
              'target_types': ['mac'],
              'max_packet_burst': 3,
            }),
          );
        },
      );
      WakeRelayEdit? result;
      await tester.pumpWidget(
        MaterialApp(
          home: Builder(
            builder: (context) => TextButton(
              onPressed: () async => result = await showDialog<WakeRelayEdit>(
                context: context,
                builder: (_) =>
                    WakeRelayEditor(profile: pc, secureClient: client),
              ),
              child: const Text('Open'),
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
      await tester.ensureVisible(find.text('Import enrollment file'));
      await tester.tap(find.text('Import enrollment file'));
      await tester.pumpAndSettle();
      expect(find.text('Review relay enrollment'), findsOneWidget);
      expect(checks, 0);
      expect(await const WakeRelayStore().load(), isEmpty);
      await tester.tap(find.byType(DropdownButtonFormField<String>).last);
      await tester.pumpAndSettle();
      await tester.tap(find.text('02:10:20:30:40:50').last);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Use enrollment'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();
      expect(await const WakeRelayStore().load(), isEmpty);
      expect(checks, 0);
      await tester.ensureVisible(find.text('Test relay connection'));
      await tester.tap(find.text('Test relay connection'));
      await tester.pumpAndSettle();
      expect(checks, 1);
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();
      final saved = (await const WakeRelayStore().load()).single;
      expect(saved.name, 'Imported helper');
      expect(saved.localEndpoint, 'https://192.168.1.20:9443');
      expect(saved.token, 'b' * 64);
      expect(result!.binding!.relayId, saved.id);
      expect(result!.binding!.mac, '02:10:20:30:40:50');
    },
  );
}

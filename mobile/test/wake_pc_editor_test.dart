import 'dart:convert';
import 'dart:async';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:tapmypc_mobile/connection.dart';
import 'package:tapmypc_mobile/ui/wake_pc_editor.dart';
import 'package:tapmypc_mobile/wake_relay.dart';
import 'package:tapmypc_mobile/wake_on_lan.dart';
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
    'saved secure access stays compact and links to the dedicated guide on small screens',
    (tester) async {
      tester.view.physicalSize = const Size(320, 740);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      const configured = PcProfile(
        'Home desktop',
        'https://192.168.1.10',
        'pin',
        'pc-token',
        wakeRelay: WakeRelayBinding('saved-secure', '02:10:20:30:40:50'),
      );
      await const WakeRelayStore().put(
        const WakeRelayConfig(
          id: 'saved-secure',
          name: 'Home relay',
          endpoint: 'https://100.80.90.100:9443',
          kind: WakeRelayConfig.secureProtocol,
          localEndpoint: 'https://192.168.1.20:9443',
          token:
              'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
          spki:
              'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',
          relayIdentity: 'test-relay',
        ),
      );
      await tester.pumpWidget(
        MaterialApp(
          builder: (context, child) => MediaQuery(
            data: MediaQuery.of(
              context,
            ).copyWith(textScaler: TextScaler.linear(1.3)),
            child: child!,
          ),
          home: Builder(
            builder: (context) => TextButton(
              onPressed: () => showDialog<WakePcEdit>(
                context: context,
                builder: (_) => const WakePcEditor(profile: configured),
              ),
              child: const Text('Open'),
            ),
          ),
        ),
      );
      const appChannel = MethodChannel('dev.tapmypc/app');
      final calls = <MethodCall>[];
      var failGuide = false;
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(appChannel, (call) async {
            calls.add(call);
            if (failGuide) throw PlatformException(code: 'unavailable');
            return null;
          });
      addTearDown(
        () => TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
            .setMockMethodCallHandler(appChannel, null),
      );
      await tester.tap(find.text('Open'));
      await tester.pumpAndSettle();
      expect(find.text('TMP-compatible device'), findsOneWidget);
      expect(find.byType(DropdownButtonFormField<String>), findsOneWidget);
      expect(
        find.widgetWithText(TextField, 'Wake credential JSON'),
        findsNothing,
      );
      expect(find.text('Credential saved'), findsOneWidget);
      await tester.ensureVisible(find.text('Advanced details'));
      await tester.tap(find.text('Advanced details'));
      await tester.pumpAndSettle();
      final secret = tester.widget<TextField>(
        find.widgetWithText(TextField, 'Wake credential JSON'),
      );
      expect(secret.obscureText, isTrue);
      expect(
        find.textContaining('Optional if a remote address is supplied'),
        findsOneWidget,
      );
      await tester.ensureVisible(find.text('Hide advanced details'));
      await tester.tap(find.text('Hide advanced details'));
      await tester.pumpAndSettle();
      expect(
        find.widgetWithText(TextField, 'Wake credential JSON'),
        findsNothing,
      );
      expect(
        tester
            .widget<TextField>(
              find.widgetWithText(TextField, 'PC wake adapter MAC address'),
            )
            .controller!
            .text,
        '02:10:20:30:40:50',
      );
      await tester.ensureVisible(find.text('Wake PC setup guide'));
      await tester.tap(find.text('Wake PC setup guide'));
      await tester.pumpAndSettle();
      expect(calls.single.method, 'openWakeGuide');
      expect(calls.single.arguments, isNull);
      await tester.ensureVisible(find.byTooltip('Wake PC setup help'));
      await tester.tap(find.byTooltip('Wake PC setup help'));
      await tester.pumpAndSettle();
      expect(
        find.textContaining('The TMP-compatible interface is still a draft'),
        findsOneWidget,
      );
      expect(
        find.text(
          'Includes setup steps and device compatibility requirements.',
        ),
        findsOneWidget,
      );
      await tester.tap(find.text('Close'));
      await tester.pumpAndSettle();
      failGuide = true;
      await tester.ensureVisible(find.text('Wake PC setup guide'));
      await tester.tap(find.text('Wake PC setup guide'));
      await tester.pumpAndSettle();
      expect(
        find.text('Could not open the Wake PC guide. Try again.'),
        findsOneWidget,
      );
      await tester.tap(find.text('Back'));
      await tester.pumpAndSettle();
      final saved = (await const WakeRelayStore().load()).single;
      expect(saved.name, 'Home relay');
      expect(saved.token, 'a' * 64);
      expect(tester.takeException(), isNull);
    },
  );
  testWidgets(
    'switching methods retains shared adapter and local details; cancel saves nothing',
    (tester) async {
      final settings = WakeOnLanSettings.parse(
        '02:10:20:30:40:50',
        '192.168.0.255',
        '7',
      );
      final profile = pc.withWakeOnLan(settings);
      WakePcEdit? result;
      await tester.pumpWidget(
        MaterialApp(
          home: Builder(
            builder: (context) => TextButton(
              onPressed: () async => result = await showDialog<WakePcEdit>(
                context: context,
                builder: (_) => WakePcEditor(profile: profile),
              ),
              child: const Text('Open'),
            ),
          ),
        ),
      );
      await tester.tap(find.text('Open'));
      await tester.pumpAndSettle();
      final adapter = find.widgetWithText(
        TextField,
        'PC wake adapter MAC address',
      );
      await tester.enterText(adapter, '02:10:20:30:40:60');
      await tester.ensureVisible(find.text('Local network details'));
      await tester.tap(find.text('Local network details'));
      await tester.pumpAndSettle();
      await tester.enterText(find.widgetWithText(TextField, 'UDP port'), '8');
      await tester.ensureVisible(find.text('Direct local Wi-Fi'));
      await tester.tap(find.text('Direct local Wi-Fi'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Add a wake device…').last);
      await tester.pumpAndSettle();
      expect(
        tester.widget<TextField>(adapter).controller!.text,
        '02:10:20:30:40:60',
      );
      await tester.ensureVisible(find.text('Add a wake device…'));
      await tester.tap(find.text('Add a wake device…'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Direct local Wi-Fi').last);
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.text('Local network details'));
      await tester.tap(find.text('Local network details'));
      await tester.pumpAndSettle();
      expect(
        tester
            .widget<TextField>(find.widgetWithText(TextField, 'UDP port'))
            .controller!
            .text,
        '8',
      );
      await tester.tap(find.text('Back'));
      await tester.pumpAndSettle();
      expect(result, isNull);
      expect(profile.wakeOnLan, settings);
      expect(await const WakeRelayStore().load(), isEmpty);
    },
  );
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
              onPressed: () => showDialog<WakePcEdit>(
                context: context,
                builder: (_) => const WakePcEditor(profile: pc),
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
      await tester.tap(find.text('Add a wake device…').last);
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
      WakePcEdit? result;
      await tester.pumpWidget(
        MaterialApp(
          home: Builder(
            builder: (context) => Scaffold(
              body: TextButton(
                onPressed: () async {
                  result = await showDialog<WakePcEdit>(
                    context: context,
                    builder: (_) => WakePcEditor(profile: pc, client: client),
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
      await tester.tap(find.text('Add a wake device…').last);
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.text('TMP-compatible device'));
      await tester.tap(find.text('TMP-compatible device'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('RecoveryGateway').last);
      await tester.pumpAndSettle();
      await tester.enterText(
        find.widgetWithText(TextField, 'Wake device name'),
        'Helper',
      );
      await tester.enterText(
        find.widgetWithText(TextField, 'Tailscale address'),
        '100.80.90.100',
      );
      await tester.enterText(
        find.widgetWithText(TextField, 'Dashboard administrator password'),
        'test-password',
      );
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();
      expect(
        find.textContaining('Test the wake device, then choose'),
        findsOneWidget,
      );
      await tester.ensureVisible(find.text('Test connection and load targets'));
      await tester.tap(find.text('Test connection and load targets'));
      await tester.pumpAndSettle();
      expect(client.tests, 1);
      expect(find.textContaining('No wake packet was sent.'), findsOneWidget);
      await tester.ensureVisible(find.text('PC target on wake device'));
      await tester.tap(find.byType(DropdownButtonFormField<String>).last);
      await tester.pumpAndSettle();
      await tester.tap(find.textContaining('Desktop · 02:10:20:30:40:50').last);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();
      expect(result!.binding!.mac, '02:10:20:30:40:50');
      expect(result!.settings!.mac, result!.binding!.mac);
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
    WakePcEdit? result;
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
                result = await showDialog<WakePcEdit>(
                  context: context,
                  builder: (_) => WakePcEditor(
                    profile: pc.withWakeOnLan(
                      WakeOnLanSettings.parse(
                        '02:10:20:30:40:99',
                        '192.168.0.255',
                        '7',
                      ),
                    ),
                    secureClient: client,
                  ),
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
    await tester.tap(find.text('Add a wake device…').last);
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Advanced details'));
    await tester.tap(find.text('Advanced details'));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.widgetWithText(TextField, 'Wake device name'),
      'Independent',
    );
    await tester.enterText(
      find.widgetWithText(TextField, 'Home-network address'),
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
    await tester.ensureVisible(find.text('Test wake device'));
    await tester.tap(find.text('Test wake device'));
    await tester.pumpAndSettle();
    expect(checks, 1);
    expect(find.textContaining('does not validate'), findsOneWidget);
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(result!.binding!.mac, '02:10:20:30:40:50');
    expect(result!.settings!.mac, result!.binding!.mac);
    expect(result!.settings!.destination, '192.168.0.255');
    expect(result!.settings!.port, 7);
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
    WakePcEdit? result;
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => Scaffold(
            body: TextButton(
              onPressed: () async {
                result = await showDialog<WakePcEdit>(
                  context: context,
                  builder: (_) => const WakePcEditor(profile: configured),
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
    expect(result!.settings!.mac, '02:10:20:30:40:50');
    expect(result!.settings!.port, 9);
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
      WakePcEdit? result;
      await tester.pumpWidget(
        MaterialApp(
          home: Builder(
            builder: (context) => TextButton(
              onPressed: () async => result = await showDialog<WakePcEdit>(
                context: context,
                builder: (_) => WakePcEditor(profile: pc, secureClient: client),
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
      await tester.tap(find.text('Add a wake device…').last);
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.text('Import enrollment file'));
      await tester.tap(find.text('Import enrollment file'));
      await tester.pumpAndSettle();
      expect(find.text('Review wake access'), findsOneWidget);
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
      await tester.ensureVisible(find.text('Test wake device'));
      await tester.tap(find.text('Test wake device'));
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

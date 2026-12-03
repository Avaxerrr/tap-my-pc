import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:tapmypc_mobile/connection.dart';
import 'package:tapmypc_mobile/home_screen.dart';
import 'package:tapmypc_mobile/main.dart';
import 'package:tapmypc_mobile/ui/app_theme.dart';
import 'package:tapmypc_mobile/ui/widgets.dart';

const testProfile = PcProfile(
  'Test desktop',
  'https://192.168.0.239:45831',
  'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
  'test-credential-never-sent',
);

class FakePcApi extends PcApi {
  FakePcApi([super.profile = testProfile]);
  final failures = <String, Object>{};
  final calls = <String>[];
  final powerRequests = <Object?>[];
  Map<String, dynamic>? networkConnection;
  bool supportsImmediatePower = false;
  int closeCount = 0;

  @override
  void close() {
    closeCount++;
    super.close();
  }

  @override
  Future<dynamic> request(
    String path, {
    String method = 'GET',
    Object? body,
  }) async {
    calls.add('$method $path');
    if (failures[path] case final error?) throw error;
    return switch (path) {
      '/status' => {
        'pcName': profile.name,
        'capabilities': {
          'audio': true,
          'media': true,
          'display': true,
          'sleep': true,
          'hibernate': true,
        },
        if (supportsImmediatePower) 'supportsImmediatePower': true,
        'audio': {'volume': 35, 'muted': false},
        'bluetooth': {'state': 'On', 'canControl': true},
        'scheduler': {'pending': null},
        if (networkConnection != null) 'networkConnection': networkConnection,
      },
      '/audio/outputs' => [
        {'id': 'speakers', 'name': 'Test speakers', 'isDefault': true},
      ],
      '/monitors' => [
        {
          'id': 'screen',
          'name': 'Test monitor',
          'canSetBrightness': false,
          'canSetPower': false,
        },
      ],
      '/shortcuts' => [],
      '/power' => _acceptPower(body),
      _ => throw StateError('Unexpected request: $method $path'),
    };
  }

  Map<String, Object> _acceptPower(Object? body) {
    powerRequests.add(body);
    return {'accepted': true};
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() {
    FlutterSecureStorage.setMockInitialValues({
      'tapmypc.profiles.v1': jsonEncode([testProfile.toJson()]),
      'tapmypc.selected.v1': testProfile.pin,
    });
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(
          const MethodChannel('dev.tapmypc/discovery'),
          (_) async => null,
        );
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(
          const MethodChannel('dev.tapmypc/app'),
          (_) async => {'version': 'test', 'build': 7},
        );
  });
  Future<void> render(WidgetTester tester, FakePcApi api) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: appTheme(AccentPalette.choices.first),
        home: RemotePage(createApi: (_) => api),
      ),
    );
    await tester.pumpAndSettle();
  }

  Future<void> dispose(WidgetTester tester) async {
    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pump();
  }

  testWidgets('A launcher Desktop request targets the named saved PC', (
    tester,
  ) async {
    const target = PcProfile(
      'Launcher target',
      'https://192.168.0.240:45831',
      'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',
      'test-credential-never-sent',
    );
    FlutterSecureStorage.setMockInitialValues({
      'tapmypc.profiles.v1': jsonEncode([
        testProfile.toJson(),
        target.toJson(),
      ]),
      'tapmypc.selected.v1': testProfile.pin,
    });
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    String? pending = homeProfileId(target);
    messenger.setMockMethodCallHandler(homeScreenChannel, (call) async {
      if (call.method != 'takeDesktopRequest') return null;
      final request = pending;
      pending = null;
      return request;
    });
    addTearDown(
      () => messenger.setMockMethodCallHandler(homeScreenChannel, null),
    );
    final clients = <FakePcApi>[];
    await tester.pumpWidget(
      MaterialApp(
        theme: appTheme(AccentPalette.choices.first),
        home: RemotePage(
          createApi: (profile) {
            final client = FakePcApi(profile);
            clients.add(client);
            return client;
          },
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('Launcher target'), findsOneWidget);
    expect(
      find.text('Remote Desktop is unavailable for Launcher target.'),
      findsOneWidget,
    );
    expect(
      clients.any(
        (client) =>
            client.profile.pin == target.pin &&
            client.calls.contains('GET /status'),
      ),
      isTrue,
    );
    expect(clients.expand((client) => client.powerRequests), isEmpty);
    await dispose(tester);
  });

  for (final (action, supportsImmediatePower, expectedDelay) in [
    ('Lock', true, 0),
    ('Sleep', true, 0),
    ('Hibernate', true, 0),
    ('Restart', true, 10),
    ('Sleep', false, 3),
  ]) {
    testWidgets('$action sends a confirmed $expectedDelay-second delay', (
      tester,
    ) async {
      final api = FakePcApi()..supportsImmediatePower = supportsImmediatePower;
      await render(tester, api);
      await tester.tap(find.text('Power').last);
      await tester.pumpAndSettle();
      final button = find.widgetWithText(OutlinedButton, action).first;
      await tester.ensureVisible(button);
      await tester.tap(button);
      await tester.pumpAndSettle();
      expect(api.powerRequests, isEmpty);
      await tester.tap(find.text('Confirm'));
      await tester.pumpAndSettle();
      expect(api.powerRequests.single, {
        'action': action,
        'delaySeconds': expectedDelay,
        'confirmed': true,
      });
      expect(find.byKey(const Key('pending-action')), findsNothing);
      await dispose(tester);
    });
  }

  testWidgets(
    'Connection dialog pauses background reads and keeps pairing on cancel',
    (tester) async {
      final api = FakePcApi();
      final appearance = AppearanceController();
      addTearDown(appearance.dispose);
      await tester.pumpWidget(
        AppearanceScope(
          controller: appearance,
          child: MaterialApp(
            theme: appTheme(AccentPalette.choices.first),
            home: RemotePage(createApi: (_) => api),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Settings'));
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.text('Connection'));
      await tester.tap(find.text('Connection'));
      await tester.pumpAndSettle();
      expect(find.text('Automatic').hitTestable(), findsOneWidget);
      expect(find.text('Bluetooth only'), findsOneWidget);
      final before = api.calls.length;
      await tester.pump(const Duration(seconds: 12));
      expect(api.calls.length, before);
      await tester.tap(find.text('Back'));
      await tester.pumpAndSettle();
      expect(find.text('Accent color'), findsOneWidget);
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(
        find.text('Connected to Test desktop · Local network'),
        findsOneWidget,
      );
      expect(api.calls.length, greaterThan(before));
      final saved = await const ProfileStore().load();
      expect(saved.single.token, testProfile.token);
      expect(saved.single.pin, testProfile.pin);
      expect(api.calls.where((c) => !c.startsWith('GET ')), isEmpty);
      await dispose(tester);
    },
  );

  testWidgets(
    'Bluetooth only waits for system pairing before changing routes',
    (tester) async {
      final bluetoothProfile = testProfile.withBluetoothAddress(
        '02:00:00:00:00:01',
      );
      FlutterSecureStorage.setMockInitialValues({
        'tapmypc.profiles.v1': jsonEncode([bluetoothProfile.toJson()]),
        'tapmypc.selected.v1': bluetoothProfile.pin,
      });
      final api = FakePcApi(bluetoothProfile);
      final appearance = AppearanceController();
      addTearDown(appearance.dispose);
      final pairing = Completer<void>();
      final calls = <MethodCall>[];
      const channel = MethodChannel('dev.tapmypc/bluetooth');
      final messenger =
          TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(channel, (call) async {
        calls.add(call);
        if (call.method == 'requestAccess') return true;
        if (call.method != 'pair') {
          throw StateError('Unexpected Bluetooth call: ${call.method}');
        }
        await pairing.future;
        return null;
      });
      addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
      await tester.pumpWidget(
        AppearanceScope(
          controller: appearance,
          child: MaterialApp(
            theme: appTheme(AccentPalette.choices.first),
            home: RemotePage(createApi: (_) => api),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Settings'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Connection'));
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.text('Bluetooth only'));
      await tester.tap(find.text('Bluetooth only'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 350));

      expect(calls.map((call) => call.method), ['requestAccess', 'pair']);
      expect(calls.last.arguments, {
        'address': bluetoothProfile.bluetoothAddress,
      });
      expect((await const ProfileStore().load()).single.connectionMode, 'auto');

      pairing.completeError(
        PlatformException(
          code: 'pairing_failed',
          message: 'Bluetooth pairing was canceled.',
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('Bluetooth pairing was canceled.'), findsOneWidget);
      expect(
        find.text('Connected to Test desktop · Local network'),
        findsOneWidget,
      );
      expect((await const ProfileStore().load()).single.connectionMode, 'auto');
      await dispose(tester);
    },
  );

  testWidgets('A failed status connection closes before the next poll', (
    tester,
  ) async {
    final initial = FakePcApi();
    final reconnected = FakePcApi();
    var attempts = 0;
    await tester.pumpWidget(
      MaterialApp(
        theme: appTheme(AccentPalette.choices.first),
        home: RemotePage(
          createApi: (_) => attempts++ == 0 ? initial : reconnected,
        ),
      ),
    );
    await tester.pumpAndSettle();
    initial.failures['/status'] = const SocketException('The PC is asleep.');

    await tester.pump(const Duration(seconds: 2));
    await tester.pumpAndSettle();
    expect(find.text('Offline'), findsOneWidget);
    expect(initial.closeCount, 1);
    final oldCalls = initial.calls.length;

    await tester.pump(const Duration(seconds: 2));
    await tester.pumpAndSettle();
    expect(
      find.text('Connected to Test desktop · Local network'),
      findsOneWidget,
    );
    expect(reconnected.calls.first, 'GET /status');
    expect(initial.calls, hasLength(oldCalls));
    await dispose(tester);
  });

  for (final route in ['/monitors', '/audio/outputs', '/shortcuts']) {
    testWidgets(
      '$route failure keeps reachable PC connected and other controls enabled',
      (tester) async {
        final api = FakePcApi()
          ..failures[route] = PcApiException(
            500,
            'Windows could not complete this command.',
          );
        await render(tester, api);
        expect(
          find.text('Connected to Test desktop · Local network'),
          findsOneWidget,
        );
        expect(find.text('Offline'), findsNothing);
        expect(
          tester
              .widget<OutlinedButton>(
                find.widgetWithText(OutlinedButton, 'Mute'),
              )
              .onPressed,
          isNotNull,
        );
        if (route == '/monitors') {
          await tester.tap(find.text('Devices').last);
          await tester.pumpAndSettle();
          expect(
            find.textContaining(
              'Individual display controls could not be loaded (HTTP 500)',
            ),
            findsOneWidget,
          );
          expect(find.text('Bluetooth'), findsOneWidget);
        } else {
          final warning = find.textContaining(
            route == '/shortcuts'
                ? 'Shortcuts could not be loaded'
                : 'Audio outputs could not be loaded',
          );
          await tester.ensureVisible(warning);
          expect(warning, findsOneWidget);
        }
        expect(api.calls.where((c) => !c.startsWith('GET ')), isEmpty);
        expect(tester.takeException(), isNull);
        await dispose(tester);
      },
    );
  }

  testWidgets('Revoked credentials on a device request still require pairing', (
    tester,
  ) async {
    final api = FakePcApi()
      ..failures['/monitors'] = PcApiException(401, 'Pair this device.');
    await render(tester, api);
    expect(
      find.textContaining('Pairing required. Scan a new QR'),
      findsOneWidget,
    );
    expect(
      tester
          .widget<OutlinedButton>(find.widgetWithText(OutlinedButton, 'Mute'))
          .onPressed,
      isNull,
    );
    final calls = api.calls.length;
    await tester.pump(const Duration(seconds: 12));
    expect(api.calls.length, calls);
    await dispose(tester);
  });

  testWidgets('Offline PC sends one saved wake packet and waits for status', (
    tester,
  ) async {
    final api = FakePcApi()
      ..failures['/status'] = const SocketException('PC cannot be reached.');
    final appearance = AppearanceController();
    addTearDown(appearance.dispose);
    final messages = <MethodCall>[];
    const channel = MethodChannel('dev.tapmypc/wake_on_lan');
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(channel, (call) async {
      messages.add(call);
      return null;
    });
    addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
    await tester.pumpWidget(
      AppearanceScope(
        controller: appearance,
        child: MaterialApp(
          theme: appTheme(AccentPalette.choices.first),
          home: RemotePage(createApi: (_) => api),
        ),
      ),
    );
    await tester.pumpAndSettle();

    expect(find.text('Wake PC'), findsNothing);
    await tester.tap(find.text('Power').last);
    await tester.pumpAndSettle();
    expect(find.text('Wake settings'), findsNothing);
    expect(find.text('Wake-on-LAN'), findsNothing);
    final powerGrid = find.ancestor(
      of: find.text('Lock'),
      matching: find.byType(ActionGrid),
    );
    expect(
      tester
          .widget<ActionGrid>(powerGrid)
          .children
          .cast<ActionTile>()
          .map((tile) => tile.label),
      ['Wake PC', 'Lock', 'Sleep', 'Hibernate', 'Restart', 'Shut down'],
    );
    expect(find.text('Configure Wake PC in Settings.'), findsOneWidget);
    expect(
      tester
          .widget<OutlinedButton>(
            find.widgetWithText(OutlinedButton, 'Wake PC'),
          )
          .onPressed,
      isNull,
    );
    await tester.tap(find.byTooltip('Settings'));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.widgetWithText(ListTile, 'Wake PC'));
    await tester.tap(find.widgetWithText(ListTile, 'Wake PC'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Back'));
    await tester.pumpAndSettle();
    expect(find.text('Accent color'), findsOneWidget);
    await tester.tap(find.widgetWithText(ListTile, 'Wake PC'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(
      find.text('Enter the PC network adapter’s MAC address.'),
      findsOneWidget,
    );
    expect(find.widgetWithText(ListTile, 'Wake relay'), findsNothing);
    await tester.enterText(
      find.widgetWithText(TextField, 'PC wake adapter MAC address'),
      '02-12-34-56-78-9a',
    );
    await tester.ensureVisible(find.text('Local network details'));
    await tester.tap(find.text('Local network details'));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.widgetWithText(TextField, 'Destination IPv4'),
      '192.168.0.255',
    );
    await tester.enterText(find.widgetWithText(TextField, 'UDP port'), '7');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();

    final saved = (await const ProfileStore().load()).single;
    expect(saved.token, testProfile.token);
    expect(
      saved.atAddress('https://192.168.0.15:45831').wakeOnLan?.mac,
      '02:12:34:56:78:9A',
    );
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    await tester.tap(find.text('Wake PC'));
    await tester.pumpAndSettle();
    expect(find.text('Offline'), findsOneWidget);
    expect(find.text('Wake packet sent. Waiting for PC…'), findsOneWidget);
    expect(messages.single.method, 'send');
    expect(messages.single.arguments, {
      'destination': '192.168.0.255',
      'port': 7,
      'packet': [
        ...List.filled(6, 0xff),
        for (var repeat = 0; repeat < 16; repeat++) ...[
          0x02,
          0x12,
          0x34,
          0x56,
          0x78,
          0x9a,
        ],
      ],
    });

    api.networkConnection = {
      'wakeOnLan': {
        'mac': '02:00:00:00:00:01',
        'destination': '192.168.0.191',
        'port': 9,
      },
    };
    api.failures.clear();
    await tester.pump(const Duration(seconds: 2));
    await tester.pumpAndSettle();
    expect(find.text('Test desktop is back online.'), findsOneWidget);
    expect(
      find.text('Wake PC becomes available when this PC is offline.'),
      findsOneWidget,
    );
    expect(
      tester
          .widget<OutlinedButton>(
            find.widgetWithText(OutlinedButton, 'Wake PC'),
          )
          .onPressed,
      isNull,
    );
    final detected = (await const ProfileStore().load()).single;
    expect(detected.automaticWakeOnLan?.destination, '192.168.0.191');
    expect(detected.effectiveWakeOnLan?.destination, '192.168.0.255');
    expect(messages, hasLength(1));
    expect(api.calls.where((call) => !call.startsWith('GET ')), isEmpty);

    await tester.tap(find.byTooltip('Settings'));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.widgetWithText(ListTile, 'Wake PC'));
    await tester.tap(find.widgetWithText(ListTile, 'Wake PC'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Local network details'));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Use automatic'));
    await tester.tap(find.text('Use automatic'));
    await tester.pumpAndSettle();
    // Reset is a draft until the combined screen is explicitly saved.
    expect((await const ProfileStore().load()).single.wakeOnLan, isNotNull);
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    final automatic = (await const ProfileStore().load()).single;
    expect(automatic.wakeOnLan, isNull);
    expect(automatic.effectiveWakeOnLan?.destination, '192.168.0.191');
    expect(find.text('Accent color'), findsOneWidget);
    await tester.ensureVisible(find.widgetWithText(ListTile, 'Wake PC'));
    await tester.tap(find.widgetWithText(ListTile, 'Wake PC'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Local network details'));
    await tester.pumpAndSettle();
    expect(
      tester
          .widget<TextField>(find.widgetWithText(TextField, 'Destination IPv4'))
          .controller!
          .text,
      '192.168.0.191',
    );
    await tester.tap(find.text('Back'));
    await tester.pumpAndSettle();
    expect(find.text('Accent color'), findsOneWidget);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();

    api.failures['/status'] = const SocketException('PC cannot be reached.');
    for (var poll = 0; poll < 2; poll++) {
      await tester.pump(const Duration(seconds: 2));
      await tester.pumpAndSettle();
      expect(find.text('Offline'), findsOneWidget);
      expect(
        find.text(
          'Could not reach Test desktop using the selected connection mode. Check Connection settings and diagnostics. Router or guest Wi-Fi isolation may block local access.',
        ),
        findsOneWidget,
      );
    }
    await dispose(tester);
  });

  testWidgets('Failed status keeps controls offline', (tester) async {
    final api = FakePcApi()
      ..failures['/status'] = const SocketException('PC cannot be reached.');
    await render(tester, api);
    expect(find.text('Offline'), findsOneWidget);
    expect(
      tester
          .widget<OutlinedButton>(find.widgetWithText(OutlinedButton, 'Mute'))
          .onPressed,
      isNull,
    );
    expect(api.calls, ['GET /status']);
    await dispose(tester);
  });

  testWidgets(
    'Device errors recover on existing polling without replaying commands',
    (tester) async {
      final api = FakePcApi()
        ..failures['/monitors'] = PcApiException(500, 'Device read failed.');
      await render(tester, api);
      await tester.tap(find.text('Devices').last);
      await tester.pumpAndSettle();
      expect(
        find.textContaining('Individual display controls could not be loaded'),
        findsOneWidget,
      );
      api.failures.clear();
      await tester.pump(const Duration(seconds: 10));
      await tester.pumpAndSettle();
      expect(
        find.text('Connected to Test desktop · Local network'),
        findsOneWidget,
      );
      expect(find.text('Test monitor'), findsOneWidget);
      expect(find.textContaining('could not be loaded'), findsNothing);
      expect(api.calls.where((c) => !c.startsWith('GET ')), isEmpty);
      await dispose(tester);
    },
  );
  testWidgets(
    'Rapid audio commands share status refresh without reloading device lists',
    (tester) async {
      final api = FakePcApi();
      await render(tester, api);
      api.calls.clear();
      for (var i = 0; i < 3; i++) {
        await tester.tap(find.widgetWithText(OutlinedButton, 'Mute'));
        await tester.pump(const Duration(milliseconds: 50));
      }
      expect(api.calls.where((c) => !c.startsWith('GET ')), hasLength(3));
      expect(api.calls.where((c) => c.startsWith('GET ')), isEmpty);
      await tester.pump(const Duration(milliseconds: 250));
      await tester.pumpAndSettle();
      expect(api.calls.where((c) => c.startsWith('GET ')), ['GET /status']);
      await dispose(tester);
    },
  );
}

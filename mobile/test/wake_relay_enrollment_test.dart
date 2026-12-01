import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:tapmypc_mobile/ui/wake_relay_enrollment_page.dart';
import 'package:tapmypc_mobile/wake_relay_enrollment.dart';

Map<String, Object> fixture() => {
  'format': 'wake-relay-enrollment-1-experimental',
  'revision': '1-draft.1',
  'name': 'Home relay',
  'relay_id': 'relay-test-identity',
  'spki_sha256': 'a' * 64,
  'token': 'b' * 64,
  'local_endpoint': 'https://192.168.1.20:9443',
  'remote_endpoint': 'https://100.100.10.20:9443',
  'macs': ['02:10:20:30:40:50'],
};

void main() {
  test(
    'dashboard enrollment imports identity, both routes and authorized hints',
    () {
      final e = WakeRelayEnrollment.parse(jsonEncode(fixture()));
      expect(e.localEndpoint, 'https://192.168.1.20:9443');
      expect(e.remoteEndpoint, 'https://100.100.10.20:9443');
      expect(e.macs, ['02:10:20:30:40:50']);
      expect(jsonDecode(e.credentialJson())['token'], 'b' * 64);
    },
  );

  test('older USB exports without addresses remain usable', () {
    final f = fixture()
      ..remove('local_endpoint')
      ..remove('remote_endpoint')
      ..remove('name');
    final e = WakeRelayEnrollment.parse(jsonEncode(f));
    expect(e.name, 'Wake device');
    expect(e.localEndpoint, isEmpty);
    expect(e.remoteEndpoint, isEmpty);
  });

  test('rejects private keys, incompatible formats and malformed identity', () {
    for (final change in [
      {'private_key': 'DO NOT IMPORT'},
      {'format': 'some-other-service'},
      {'revision': '2'},
      {'spki_sha256': 'wrong'},
      {'token': 'short'},
      {'name': 'bad\nname'},
    ]) {
      expect(
        () => WakeRelayEnrollment.parse(jsonEncode({...fixture(), ...change})),
        throwsFormatException,
      );
    }
  });

  test(
    'rejects redirects-as-data and endpoints with credentials or commands',
    () {
      for (final endpoint in [
        'http://192.168.1.20:9443',
        'https://user:password@192.168.1.20:9443',
        'https://192.168.1.20:9443/wake',
        'https://relay.example.com',
        'https://127.0.0.1',
      ]) {
        expect(
          () => WakeRelayEnrollment.parse(
            jsonEncode({...fixture(), 'local_endpoint': endpoint}),
          ),
          throwsFormatException,
        );
      }
      expect(
        () => WakeRelayEnrollment.parse('https://example.com/enrollment'),
        throwsFormatException,
      );
    },
  );

  test('rejects duplicate, multicast and excessive target hints', () {
    for (final macs in [
      ['02:10:20:30:40:50', '02-10-20-30-40-50'],
      ['01:10:20:30:40:50'],
      List.filled(13, '02:10:20:30:40:50'),
      [123],
    ]) {
      expect(
        () =>
            WakeRelayEnrollment.parse(jsonEncode({...fixture(), 'macs': macs})),
        throwsFormatException,
      );
    }
  });

  test('bounds untrusted enrollment input', () {
    expect(() => WakeRelayEnrollment.parse(' ' * 8193), throwsFormatException);
    expect(
      () => WakeRelayEnrollment.parse(
        jsonEncode({...fixture(), 'padding': '界' * 3000}),
      ),
      throwsFormatException,
    );
  });

  testWidgets('review does not silently replace a known PC adapter', (
    tester,
  ) async {
    String? result;
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () async => result = await reviewRelayEnrollment(
              context,
              WakeRelayEnrollment.parse(jsonEncode(fixture())),
              pcName: 'Selected desktop',
              knownMac: '02:AA:BB:CC:DD:EE',
            ),
            child: const Text('Review'),
          ),
        ),
      ),
    );
    await tester.tap(find.text('Review'));
    await tester.pumpAndSettle();
    expect(
      find.textContaining('is absent from this enrollment'),
      findsOneWidget,
    );
    final button = tester.widget<FilledButton>(
      find.widgetWithText(FilledButton, 'Use enrollment'),
    );
    expect(button.onPressed, isNull);
    expect(find.text('b' * 64), findsNothing);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(result, isNull);
  });
}

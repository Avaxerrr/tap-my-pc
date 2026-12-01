import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:tapmypc_mobile/connection.dart';
import 'package:tapmypc_mobile/home_screen.dart';
import 'package:tapmypc_mobile/wake_on_lan.dart';
import 'package:tapmypc_mobile/wake_pc.dart';
import 'package:tapmypc_mobile/wake_relay.dart';

const relay = WakeRelayConfig(
  id: 'relay-one',
  name: 'Wake helper',
  endpoint: 'http://100.80.90.100',
  password: 'test-password',
);
const cookie = 'ts_session=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa';
final challenge = {
  'supported': true,
  'algorithm': 'PBKDF2-HMAC-SHA256',
  'iterations': 2,
  'salt': '11' * 16,
  'nonce': '22' * 16,
  'context': 'test-context',
};

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  test(
    'endpoint is numeric tailnet HTTP only, without injected paths or credentials',
    () {
      expect(relayEndpoint('100.80.90.100:8080'), 'http://100.80.90.100:8080');
      for (final value in [
        '192.168.1.7',
        'https://100.80.90.100',
        'example.com',
        '100.63.1.1',
        '100.128.0.1',
        'http://user@100.80.90.100',
        'http://100.80.90.100/api/wol',
        'http://100.80.90.100?x=1',
        'http://100.80.90.100#x',
        '127.0.0.1',
        'http://100.80.90.100:0',
      ]) {
        expect(
          () => relayEndpoint(value),
          throwsFormatException,
          reason: value,
        );
      }
    },
  );

  test('proof matches independent PBKDF2-HMAC-SHA256 reference', () {
    expect(
      relayProof({...challenge, 'password': relay.password}),
      '1cacc677ff3a80efda8afeddf68584e20d53a997b6c29bd445cdbae484294000',
    );
  });

  test(
    'read-only test authenticates, lists targets and logs out without wake',
    () async {
      final calls = <String>[];
      final client = RecoveryGatewayRelay(
        request: (endpoint, path, body, session) async {
          calls.add(path);
          expect(endpoint, relay.endpoint);
          if (path == '/api/auth/challenge') {
            return RelayReply(200, jsonEncode(challenge));
          }
          if (path == '/api/auth/login') {
            expect(body!.keys, containsAll(['nonce', 'proof']));
            expect(body.containsKey('password'), isFalse);
            return const RelayReply(200, '{"ok":true}', cookie);
          }
          expect(session, cookie);
          if (path == '/api/wol') {
            return const RelayReply(
              200,
              '{"devices":[{"name":"Desktop","mac":"02:10:20:30:40:50"}]}',
            );
          }
          return const RelayReply(200, '{"ok":true}');
        },
      );
      final targets = await client.targets(relay);
      expect(targets.single.mac, '02:10:20:30:40:50');
      expect(calls, [
        '/api/auth/challenge',
        '/api/auth/login',
        '/api/wol',
        '/api/auth/logout',
      ]);
    },
  );

  for (final failure in ['timeout', 'redirect', 'unauthorized', 'unverified']) {
    test(
      '$failure never replays a wake operation and logout cannot mask the result',
      () async {
        final calls = <String>[];
        final client = RecoveryGatewayRelay(
          request: (endpoint, path, body, session) async {
            calls.add(path);
            if (path == '/api/auth/challenge') {
              return RelayReply(200, jsonEncode(challenge));
            }
            if (path == '/api/auth/login') {
              return const RelayReply(200, '{"ok":true}', cookie);
            }
            if (path == '/api/auth/logout') {
              throw const SocketException('logout unavailable');
            }
            expect(path, '/api/wol/send');
            expect(body, {'mac': '02:10:20:30:40:50'});
            switch (failure) {
              case 'timeout':
                throw const SocketException('reply lost');
              case 'redirect':
                return const RelayReply(302, '{}');
              case 'unauthorized':
                return const RelayReply(401, '{}');
              default:
                return const RelayReply(200, '{"ok":true}');
            }
          },
        );
        await expectLater(
          client.send(relay, '02:10:20:30:40:50'),
          throwsA(isA<WakeRelayException>()),
        );
        expect(calls.where((p) => p == '/api/wol/send'), hasLength(1));
        expect(calls.last, '/api/auth/logout');
      },
    );
  }

  test(
    'invalid challenge bounds stop before password derivation or login',
    () async {
      for (final invalid in [
        {...challenge, 'iterations': 200001},
        {...challenge, 'salt': 'x'},
        {...challenge, 'nonce': ''},
        {...challenge, 'supported': false},
      ]) {
        var calls = 0;
        final client = RecoveryGatewayRelay(
          request: (e, p, b, c) async {
            calls++;
            return RelayReply(200, jsonEncode(invalid));
          },
        );
        await expectLater(
          client.targets(relay),
          throwsA(isA<WakeRelayException>()),
        );
        expect(calls, 1);
      }
    },
  );

  test(
    'submission success survives logout failure without claiming PC readiness',
    () async {
      final client = RecoveryGatewayRelay(
        request: (e, p, b, c) async {
          if (p == '/api/auth/challenge') {
            return RelayReply(200, jsonEncode(challenge));
          }
          if (p == '/api/auth/login') {
            return const RelayReply(200, '{"ok":true}', cookie);
          }
          if (p == '/api/auth/logout') throw const SocketException('offline');
          return const RelayReply(
            200,
            '{"ok":true,"magic_packet_sent":true,"device_state":"not_verified"}',
          );
        },
      );
      await client.send(relay, '02:10:20:30:40:50');
    },
  );

  test(
    'duplicate target MACs are rejected before presenting ambiguous choices',
    () async {
      final client = RecoveryGatewayRelay(
        request: (e, p, b, c) async {
          if (p == '/api/auth/challenge') {
            return RelayReply(200, jsonEncode(challenge));
          }
          if (p == '/api/auth/login') {
            return const RelayReply(200, '{"ok":true}', cookie);
          }
          if (p == '/api/auth/logout') {
            return const RelayReply(200, '{"ok":true}');
          }
          return const RelayReply(
            200,
            '{"devices":[{"name":"One","mac":"02:10:20:30:40:50"},{"name":"Other","mac":"02:10:20:30:40:50"}]}',
          );
        },
      );
      await expectLater(
        client.targets(relay),
        throwsA(isA<WakeRelayException>()),
      );
    },
  );

  test(
    'shared credentials are stored once; profile routes survive network updates',
    () async {
      const store = WakeRelayStore();
      await store.put(relay);
      await store.put(
        const WakeRelayConfig(
          id: 'relay-two',
          name: 'Other',
          endpoint: 'http://100.80.90.101',
          password: 'other-password',
        ),
      );
      await store.put(
        const WakeRelayConfig(
          id: 'relay-one',
          name: 'Edited',
          endpoint: 'http://100.80.90.100',
          password: 'changed-password',
        ),
      );
      final saved = await store.load();
      expect(saved, hasLength(2));
      expect(
        saved.where((r) => r.id == 'relay-one').single.password,
        'changed-password',
      );
      const profile = PcProfile(
        'PC',
        'https://192.168.1.10:45831',
        'pin',
        'pc-token',
        wakeRelay: WakeRelayBinding('relay-one', '02:10:20:30:40:50'),
      );
      final restored = PcProfile.fromJson(
        profile.toJson(),
      ).atAddress('https://100.80.90.10:45831');
      expect(restored.wakeRelay!.relayId, 'relay-one');
      expect(restored.canWake, isTrue);
      expect(jsonEncode(profile.toJson()), isNot(contains('changed-password')));
      expect(profile.withWakeRelay(null).wakeRelay, isNull);
      await expectLater(
        store.put(
          const WakeRelayConfig(
            id: '',
            name: 'Invalid',
            endpoint: 'http://100.80.90.100',
            password: 'test-password',
          ),
        ),
        throwsFormatException,
      );
      expect(await store.load(), hasLength(2));
      await store.remove('relay-one');
      expect((await store.load()).map((r) => r.id), ['relay-two']);
      expect(
        PcProfile.fromJson({
          ...profile.toJson(),
          'wakeRelay': {'invalid': true},
        }).wakeRelay,
        isNotNull,
      );
    },
  );

  test('missing relay never falls back to a local packet', () async {
    var localCalls = 0;
    const channel = MethodChannel('dev.tapmypc/wake_on_lan');
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(channel, (_) async {
      localCalls++;
      return null;
    });
    addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
    final p = PcProfile(
      'PC',
      'https://192.168.1.10:45831',
      'pin',
      'token',
      wakeOnLan: WakeOnLanSettings.parse(
        '02:10:20:30:40:50',
        '192.168.1.255',
        '9',
      ),
      wakeRelay: const WakeRelayBinding('removed', '02:10:20:30:40:50'),
    );
    await expectLater(wakePc(p), throwsA(isA<WakeRelayException>()));
    expect(localCalls, 0);
    await const ProfileStore().save([p]);
    final widget = await executeHomeAction(['wake', homeProfileId(p)]);
    expect(widget['message'], contains('saved wake device'));
    expect(localCalls, 0);
  });
}

import 'dart:convert';
import 'dart:io';
import 'package:flutter/services.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:tapmypc_mobile/connection.dart';
import 'package:tapmypc_mobile/secure_wake_relay.dart';
import 'package:tapmypc_mobile/wake_pc.dart';
import 'package:tapmypc_mobile/wake_on_lan.dart';
import 'package:tapmypc_mobile/wake_relay.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final config = WakeRelayConfig(
    id: 'saved-relay',
    name: 'Independent relay',
    kind: WakeRelayConfig.secureProtocol,
    endpoint: 'https://100.80.90.100:9443',
    localEndpoint: 'https://192.168.1.20:9443',
    token: 'a' * 64,
    spki: 'b' * 64,
    relayIdentity: 'relay-id',
  );
  Map<String, Object> info() => {
    'protocol': 'wake-relay',
    'major': 1,
    'revision': '1-draft.1',
    'relay_id': 'relay-id',
    'features': [],
    'target_types': ['mac'],
    'max_packet_burst': 3,
  };
  RelayReply reply(Object value) => RelayReply(200, jsonEncode(value));
  RelayReply ack(Map<String, Object?> body) => reply({
    'request_id': body['request_id'],
    'result': 'packet_submitted',
    'device_state': 'not_verified',
  });
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  test('secure settings round trip independently of legacy password', () async {
    await const WakeRelayStore().put(config);
    final saved = (await const WakeRelayStore().load()).single;
    expect(saved.spki, config.spki);
    expect(saved.token, config.token);
    expect(saved.toJson().containsKey('password'), false);
    expect(saved.localEndpoint, config.localEndpoint);
    expect(
      () => secureRelayEndpoint('http://192.168.1.20'),
      throwsFormatException,
    );
    expect(
      () => secureRelayEndpoint('https://user:secret@192.168.1.20'),
      throwsFormatException,
    );
    expect(
      () => secureRelayEndpoint('https://192.168.1.20/path'),
      throwsFormatException,
    );
  });
  test('local success sends exactly one POST and no remote check', () async {
    final calls = <String>[];
    final client = SecureWakeRelay(
      request: (c, e, l, b) async {
        calls.add('$l:${b == null ? 'GET' : 'POST'}');
        if (b == null) return reply(info());
        expect((b['target'] as Map)['mac'], '02:10:20:30:40:50');
        expect(
          b['request_id'],
          matches(
            RegExp(
              r'^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-8[0-9a-f]{3}-[0-9a-f]{12}$',
            ),
          ),
        );
        return ack(b);
      },
    );
    await client.send(config, '02-10-20-30-40-50');
    expect(calls, ['true:GET', 'true:POST']);
  });
  test(
    'unreachable or wrong local identity selects remote before the POST',
    () async {
      for (final failure in ['unreachable', 'identity mismatch']) {
        final calls = <String>[];
        final client = SecureWakeRelay(
          request: (c, e, l, b) async {
            calls.add('$l:${b == null ? 'GET' : 'POST'}');
            if (l) throw RelayCandidateException(failure);
            return b == null ? reply(info()) : ack(b);
          },
        );
        await client.send(config, '02:10:20:30:40:50');
        expect(calls, ['true:GET', 'false:GET', 'false:POST']);
      }
    },
  );
  test(
    'auth, malformed and incompatible responses never try another address',
    () async {
      for (final response in [
        const RelayReply(401, '{}'),
        const RelayReply(403, '{}'),
        const RelayReply(429, '{}'),
        const RelayReply(302, '{}'),
        const RelayReply(200, 'invalid'),
        reply({...info(), 'revision': 'other'}),
        reply({...info(), 'relay_id': 'other'}),
        reply({...info(), 'max_packet_burst': 4}),
        reply({...info(), 'major': 1.0}),
      ]) {
        var calls = 0;
        final client = SecureWakeRelay(
          request: (c, e, l, b) async {
            calls++;
            return response;
          },
        );
        await expectLater(
          client.send(config, '02:10:20:30:40:50'),
          throwsA(isA<WakeRelayException>()),
        );
        expect(calls, 1);
      }
    },
  );
  test(
    'POST failure, lost acknowledgement and HTTP rejection never replay',
    () async {
      for (final response in [
        null,
        const RelayReply(503, '{}'),
        reply({'result': 'packet_submitted'}),
        const RelayReply(200, 'invalid'),
      ]) {
        var gets = 0, posts = 0;
        final client = SecureWakeRelay(
          request: (c, e, l, b) async {
            if (b == null) {
              gets++;
              return reply(info());
            }
            posts++;
            if (response == null) throw const SocketException('Lost reply');
            return response;
          },
        );
        await expectLater(
          client.send(config, '02:10:20:30:40:50'),
          throwsA(isA<WakeRelayException>()),
        );
        expect(gets, 1);
        expect(posts, 1);
      }
    },
  );
  test('invalid MAC never checks or sends', () async {
    var calls = 0;
    final client = SecureWakeRelay(
      request: (c, e, l, b) async {
        calls++;
        return reply(info());
      },
    );
    await expectLater(
      client.send(config, 'FF:FF:FF:FF:FF:FF'),
      throwsFormatException,
    );
    expect(calls, 0);
  });
  test('missing endpoints and credential injection fail before transport', () {
    for (final change in [
      {'endpoint': '', 'localEndpoint': ''},
      {'token': 'a\r\nInjected: value'},
      {'spki': 'unknown'},
      {'endpoint': 'http://100.80.90.100'},
    ]) {
      expect(
        () => WakeRelayConfig.fromJson({...config.toJson(), ...change}),
        throwsFormatException,
      );
    }
  });
  test('non-waking test works without optional target listing', () async {
    var calls = 0;
    final client = SecureWakeRelay(
      request: (c, e, l, b) async {
        expect(b, isNull);
        calls++;
        return reply(info());
      },
    );
    expect((await client.check(config)).local, true);
    expect(calls, 1);
  });
  test(
    'dispatcher uses secure adapter and keeps credentials out of PC profile',
    () async {
      await const WakeRelayStore().put(config);
      const pc = PcProfile(
        'PC',
        'https://192.168.1.10',
        'pin',
        'pc-token',
        wakeRelay: WakeRelayBinding('saved-relay', '02:10:20:30:40:50'),
      );
      var posts = 0;
      await wakePc(
        pc,
        secureClient: SecureWakeRelay(
          request: (c, e, l, b) async {
            if (b != null) posts++;
            return b == null ? reply(info()) : ack(b);
          },
        ),
      );
      expect(posts, 1);
      expect(jsonEncode(pc.toJson()), isNot(contains(config.token)));
    },
  );
  test(
    'Local only retains association and uses direct sending without relay access',
    () async {
      final local = WakeOnLanSettings.parse(
        '02:10:20:30:40:50',
        '192.168.1.255',
        '9',
      );
      final pc = PcProfile(
        'PC',
        'https://192.168.1.10',
        'pin',
        'pc-token',
        wakeOnLan: local,
        wakeRelay: const WakeRelayBinding(
          'missing-relay',
          '02:10:20:30:40:50',
          localOnly: true,
        ),
      );
      var sends = 0;
      const channel = MethodChannel('dev.tapmypc/wake_on_lan');
      final messenger =
          TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(channel, (_) async {
        sends++;
        return null;
      });
      addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
      final restored = PcProfile.fromJson(pc.toJson());
      await wakePc(restored);
      expect(sends, 1);
      expect(restored.wakeRelay!.relayId, 'missing-relay');
    },
  );
}

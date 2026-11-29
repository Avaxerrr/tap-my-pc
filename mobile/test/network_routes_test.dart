import 'dart:io';
import 'dart:async';
import 'package:flutter_test/flutter_test.dart';
import 'package:tapmypc_mobile/connection.dart';
import 'package:tapmypc_mobile/selected_connection.dart';

const lan = 'https://192.168.1.10:45831';
const tail = 'https://100.80.90.100:45831';
final pc = PcProfile(
  'One PC',
  lan,
  'a' * 64,
  'same-token',
  keyPin: 'b' * 64,
  bluetoothAddress: '10:20:30:40:50:60',
  tailscaleAddress: tail,
);

class RouteApi extends PcApi {
  final Object? failure;
  final bool bt;
  final List<String> calls;
  RouteApi(super.profile, this.calls, {this.failure, this.bt = false});
  @override
  bool get isBluetooth => bt;
  @override
  Future<dynamic> request(
    String path, {
    String method = 'GET',
    Object? body,
  }) async {
    calls.add('$method ${bt ? 'Bluetooth' : profile.address}$path');
    if (failure != null) throw failure!;
    return {'pcName': 'One PC'};
  }
}

class HintRouteApi extends RouteApi {
  final Map<String, dynamic> hints;
  HintRouteApi(
    super.profile,
    super.calls, {
    super.failure,
    required this.hints,
  });
  @override
  Future<dynamic> request(
    String path, {
    String method = 'GET',
    Object? body,
  }) async {
    final status = Map<String, dynamic>.from(
      await super.request(path, method: method, body: body),
    );
    status['networkConnection'] = hints;
    return status;
  }
}

class StalledRouteApi extends RouteApi {
  final pending = Completer<Map<String, dynamic>>();
  bool closed = false;
  StalledRouteApi(super.profile, super.calls);
  @override
  Future<dynamic> request(String path, {String method = 'GET', Object? body}) {
    calls.add('$method ${profile.address}$path');
    return pending.future;
  }

  @override
  void close() {
    closed = true;
    super.close();
  }
}

void main() {
  test(
    'Ethernet loss uses an authenticated saved Wi-Fi hint without discovery or enrollment',
    () async {
      const wifiAddress = 'https://192.168.1.5:45831';
      final learned = pc.withNetworkHints({
        'localAddress': lan,
        'localCandidates': [lan, wifiAddress],
      });
      final saved = PcProfile.fromJson(learned.toJson());
      final calls = <String>[];
      final result = await connectSelectedPc(
        saved,
        [],
        wifi: (p) => RouteApi(
          p,
          calls,
          failure: p.address == lan
              ? const SocketException('Cable unplugged')
              : null,
        ),
      );
      expect(calls, ['GET $lan/status', 'GET $wifiAddress/status']);
      expect(result.profile.address, wifiAddress);
      expect(result.profile.token, pc.token);
      expect(result.profile.pin, pc.pin);
      expect(result.profile.keyPin, pc.keyPin);
      expect(result.profile.localCandidates, [lan, wifiAddress]);
      result.api.close();
      final back = await connectSelectedPc(
        result.profile,
        [],
        wifi: (p) => RouteApi(
          p,
          calls,
          failure: p.address == wifiAddress
              ? const SocketException('Listener moved')
              : null,
        ),
      );
      expect(back.profile.address, lan);
      expect(back.profile.token, pc.token);
      back.api.close();
    },
  );

  test(
    'Optional route hints are bounded, private IPv4 only and replace revoked hints',
    () {
      final learned = pc.withNetworkHints({
        'localCandidates': [
          'http://192.168.1.4:45831',
          'https://8.8.8.8:45831',
          'https://100.80.90.100:45831',
          'https://127.0.0.1:45831',
          'https://192.168.1.5:45831',
          'https://192.168.1.5:45831',
          'https://10.0.0.2:45831',
          'https://172.20.1.2:45831',
          'https://10.0.0.3:45831',
        ],
      });
      expect(learned.localCandidates, [
        'https://192.168.1.5:45831',
        'https://10.0.0.2:45831',
        'https://172.20.1.2:45831',
      ]);
      expect(
        learned.withNetworkHints({}).localCandidates,
        learned.localCandidates,
      );
      expect(
        learned.withNetworkHints({'localCandidates': []}).localCandidates,
        isEmpty,
      );
      expect(
        selectedNetworkAddresses(learned.withConnectionMode('tailscale'), []),
        [tail],
      );
      expect(
        selectedNetworkAddresses(learned.withConnectionMode('bluetooth'), []),
        isEmpty,
      );
    },
  );

  testWidgets(
    'A stalled local status is closed before Tailscale fallback after four seconds',
    (tester) async {
      final calls = <String>[];
      final stalled = StalledRouteApi(pc, calls);
      final resultFuture = connectSelectedPc(
        pc,
        [],
        wifi: (p) => p.address == lan ? stalled : RouteApi(p, calls),
      );
      await tester.pump(const Duration(seconds: 4));
      final result = await resultFuture;
      expect(stalled.closed, isTrue);
      expect(result.profile.address, tail);
      expect(calls, ['GET $lan/status', 'GET $tail/status']);
      result.api.close();
    },
  );

  test(
    'A healthy Tailscale connection is reused when LAN is still unavailable',
    () async {
      final calls = <String>[];
      final active = RouteApi(pc.atAddress(tail), calls);
      var reopened = false;
      final result = await connectSelectedPc(
        active.profile,
        [],
        activeApi: active,
        wifi: (p) {
          if (p.address == tail) reopened = true;
          return RouteApi(
            p,
            calls,
            failure: const SocketException('Unavailable'),
          );
        },
      );
      expect(reopened, isFalse);
      expect(identical(result.api, active), isTrue);
      result.api.close();
    },
  );

  test(
    'Fresh discovery has priority and preserves the saved fallback slot',
    () {
      final hints = [
        'https://192.168.1.20:45831',
        'https://192.168.1.21:45831',
        'https://192.168.1.22:45831',
      ];
      expect(selectedNetworkAddresses(pc, hints), [
        hints[0],
        hints[1],
        lan,
        tail,
      ]);
    },
  );

  test(
    'Tailscale recovery learns the new LAN address without losing identity',
    () async {
      const moved = 'https://192.168.1.25:45831';
      final calls = <String>[];
      final result = await connectSelectedPc(
        pc,
        [],
        wifi: (p) => HintRouteApi(
          p,
          calls,
          failure: p.address == lan
              ? const SocketException('Cable unplugged')
              : null,
          hints: {'localAddress': moved, 'tailscaleAddress': tail},
        ),
      );
      expect(result.profile.address, tail);
      expect(result.profile.localEndpoint, moved);
      expect(result.profile.pin, pc.pin);
      expect(result.profile.keyPin, pc.keyPin);
      expect(result.profile.token, pc.token);
      final recovered = await connectSelectedPc(
        result.profile,
        [],
        wifi: (p) => RouteApi(p, calls),
      );
      expect(recovered.profile.address, moved);
      expect(
        calls.every(
          (call) => call.startsWith('GET ') && call.endsWith('/status'),
        ),
        isTrue,
      );
      result.api.close();
      recovered.api.close();
    },
  );
  test('Saved VNC password belongs to the PC profile across route changes', () {
    final remembered = pc.withDesktopPassword('testonly');
    final restored = PcProfile.fromJson(remembered.toJson()).atAddress(tail);
    expect(restored.desktopPassword, 'testonly');
    expect(
      restored.withDesktopPassword(null).toJson(),
      isNot(contains('desktopPassword')),
    );
    expect(
      replacePcProfile(
        [restored],
        pc,
        recovering: restored,
      ).single.desktopPassword,
      isNull,
    );
  });

  test(
    'Automatic tries LAN then Tailscale before Bluetooth and retains both',
    () async {
      final calls = <String>[];
      var btCalls = 0;
      final result = await connectSelectedPc(
        pc,
        [],
        wifi: (p) => RouteApi(
          p,
          calls,
          failure: p.address == lan ? const SocketException('No LAN') : null,
        ),
        bluetooth: (p) {
          btCalls++;
          return RouteApi(p, calls, bt: true);
        },
      );
      expect(calls, ['GET $lan/status', 'GET $tail/status']);
      expect(btCalls, 0);
      expect(result.profile.localEndpoint, lan);
      expect(result.profile.tailscaleEndpoint, tail);
      expect(result.profile.pin, pc.pin);
      expect(result.profile.token, pc.token);
      result.api.close();
    },
  );

  for (final mode in ['local', 'tailscale']) {
    test('$mode only cannot fall back to another route', () async {
      final calls = <String>[];
      await expectLater(
        connectSelectedPc(
          pc.withConnectionMode(mode),
          [lan, tail],
          wifi: (p) =>
              RouteApi(p, calls, failure: const SocketException('Unavailable')),
          bluetooth: (_) => throw StateError('Must not use Bluetooth'),
        ),
        throwsA(isA<SocketException>()),
      );
      expect(calls, ['GET ${mode == 'local' ? lan : tail}/status']);
    });
  }

  test(
    'Automatic reuses active Bluetooth when higher priority routes fail',
    () async {
      final calls = <String>[];
      final active = RouteApi(pc, calls, bt: true);
      final result = await connectSelectedPc(
        pc,
        [],
        activeApi: active,
        wifi: (p) =>
            RouteApi(p, calls, failure: const SocketException('Unavailable')),
        bluetooth: (_) =>
            throw StateError('Do not open a second RFCOMM stream'),
      );
      expect(identical(result.api, active), true);
      expect(calls, [
        'GET $lan/status',
        'GET $tail/status',
        'GET Bluetooth/status',
      ]);
      result.api.close();
    },
  );

  test('Revocation stops before trying Tailscale or Bluetooth', () async {
    final calls = <String>[];
    await expectLater(
      connectSelectedPc(
        pc,
        [],
        wifi: (p) =>
            RouteApi(p, calls, failure: PcApiException(401, 'Revoked')),
        bluetooth: (_) => throw StateError('No fallback after revocation'),
      ),
      throwsA(isA<PcApiException>()),
    );
    expect(calls, ['GET $lan/status']);
  });

  test('Old combined-network profiles migrate without credential changes', () {
    for (final address in [lan, tail]) {
      final migrated = PcProfile.fromJson({
        'name': pc.name,
        'address': address,
        'pin': pc.pin,
        'keyPin': pc.keyPin,
        'token': pc.token,
        'connectionMode': 'wifi',
      });
      expect(migrated.connectionMode, address == lan ? 'local' : 'tailscale');
      expect(migrated.token, pc.token);
      expect(migrated.pin, pc.pin);
      expect(migrated.keyPin, pc.keyPin);
    }
  });

  test(
    'Authenticated hints update separate slots without switching active route',
    () {
      final learned = pc.withNetworkHints({
        'localAddress': 'https://192.168.1.11:45840',
        'tailscaleAddress': 'https://100.80.90.101:45840',
      });
      expect(learned.address, lan);
      expect(learned.localEndpoint, 'https://192.168.1.11:45840');
      expect(learned.tailscaleEndpoint, 'https://100.80.90.101:45840');
      final ignored = learned.withNetworkHints({
        'localAddress': 'https://evil.example:45831',
        'tailscaleAddress': 'http://100.80.90.100:45831',
      });
      expect(ignored.localEndpoint, learned.localEndpoint);
      expect(ignored.tailscaleEndpoint, learned.tailscaleEndpoint);
      final roundtrip = PcProfile.fromJson(learned.toJson()).atAddress(tail);
      expect(roundtrip.localEndpoint, learned.localEndpoint);
      expect(roundtrip.tailscaleEndpoint, tail);
      expect(roundtrip.token, pc.token);
    },
  );

  test('Bare IP uses known port and explicit advanced port is validated', () {
    expect(
      configuredNetworkAddress('100.80.90.100', pc, tailscale: true),
      tail,
    );
    expect(
      configuredNetworkAddress(
        '100.80.90.100',
        pc,
        tailscale: true,
        port: '45840',
      ),
      'https://100.80.90.100:45840',
    );
    expect(
      () => configuredNetworkAddress('100.80.90.100', pc, tailscale: false),
      throwsFormatException,
    );
    expect(
      () => configuredNetworkAddress('192.168.1.10', pc, tailscale: true),
      throwsFormatException,
    );
    expect(
      () => configuredNetworkAddress(
        '100.80.90.100',
        pc,
        tailscale: true,
        port: 'bad',
      ),
      throwsFormatException,
    );
  });
}

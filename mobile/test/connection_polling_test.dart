import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:tapmypc_mobile/connection.dart';
import 'package:tapmypc_mobile/connection_polling.dart';

class PendingStatusApi extends PcApi {
  PendingStatusApi(super.profile);

  final status = Completer<Map<String, dynamic>>();
  bool closed = false;

  @override
  Future<dynamic> request(String path, {String method = 'GET', Object? body}) {
    expect(path, '/status');
    return status.future;
  }

  @override
  void close() {
    closed = true;
    super.close();
  }
}

class ControlledApi extends PcApi {
  ControlledApi(super.profile, {this.bluetooth = false});
  final bool bluetooth;
  Object? error;
  Completer<Map<String, dynamic>>? pending;
  final calls = <String>[];
  bool closed = false;
  @override
  bool get isBluetooth => bluetooth;
  @override
  String get transportLabel => bluetooth ? 'Bluetooth' : super.transportLabel;
  @override
  Future<dynamic> request(
    String path, {
    String method = 'GET',
    Object? body,
  }) async {
    calls.add('$method $path');
    if (error != null) throw error!;
    return pending?.future ?? {'pcName': profile.name};
  }

  @override
  void close() {
    closed = true;
    super.close();
  }
}

void main() {
  testWidgets(
    'Failed upgrades time out independently and rotate through saved alternatives',
    (tester) async {
      const lan = 'https://192.168.1.10:45831';
      const alternate = 'https://192.168.1.11:45831';
      final profile = PcProfile(
        'PC',
        lan,
        'a' * 64,
        'test-token',
        tailscaleAddress: 'https://100.80.90.100:45831',
        localCandidates: [alternate],
      );
      final active = ControlledApi(
        profile.atAddress(profile.tailscaleEndpoint!),
      );
      final stalled = <ControlledApi>[];
      var initial = true;
      final polling = PcConnectionPolling(
        createApi: (p) {
          if (isTailscaleAddress(p.address)) {
            initial = false;
            return active;
          }
          if (initial) {
            return ControlledApi(p)
              ..error = const SocketException('Unavailable');
          }
          final probe = ControlledApi(p)
            ..pending = Completer<Map<String, dynamic>>();
          stalled.add(probe);
          return probe;
        },
      );
      polling.start((_) {});
      Future<void> refresh() => polling.refresh(
        profile,
        [],
        isCurrent: () => true,
        canAdoptConnection: () => true,
        onReconnecting: () {},
        onStatus: (_) async => false,
        onDevices: (_) {},
        onFailure: (error) => fail('$error'),
      );
      await refresh();
      await tester.pump(const Duration(seconds: 4));
      expect(stalled.single.closed, isTrue);
      await refresh();
      expect(polling.api, same(active));
      expect(active.closed, isFalse);
      await tester.pump(const Duration(seconds: 6));
      await refresh();
      expect(stalled.last.profile.address, alternate);
      expect(polling.api, same(active));
      polling.dispose();
      for (final probe in stalled) {
        if (!probe.pending!.isCompleted) probe.pending!.complete({});
      }
      await tester.pump();
    },
  );

  for (final bluetooth in [false, true]) {
    testWidgets(
      '${bluetooth ? "Bluetooth" : "Tailscale"} stays responsive during stalled preferred checks',
      (tester) async {
        const lan = 'https://192.168.1.10:45831';
        const tail = 'https://100.80.90.100:45831';
        final profile = PcProfile(
          'PC',
          lan,
          'a' * 64,
          'test-token',
          keyPin: 'b' * 64,
          tailscaleAddress: tail,
          bluetoothAddress: '10:20:30:40:50:60',
        );
        final active = ControlledApi(
          bluetooth ? profile : profile.atAddress(tail),
          bluetooth: bluetooth,
        );
        final slow = ControlledApi(profile)
          ..pending = Completer<Map<String, dynamic>>();
        var lanCalls = 0;
        final polling = PcConnectionPolling(
          createApi: (p) {
            if (p.address == tail && !bluetooth) return active;
            if (p.address == lan && lanCalls++ > 0) return slow;
            return ControlledApi(p)
              ..error = const SocketException('Unavailable');
          },
          createBluetooth: (_) => active,
        );
        polling.start((_) {});
        var current = true, adopt = true;
        final readings = <PcStatusReading>[];
        Future<void> refresh() => polling.refresh(
          profile,
          [],
          isCurrent: () => current,
          canAdoptConnection: () => adopt,
          onReconnecting: () {},
          onStatus: (reading) async {
            readings.add(reading);
            return false;
          },
          onDevices: (_) => fail('No device load'),
          onFailure: (error) => fail('Unexpected failure: $error'),
        );
        await refresh();
        expect(polling.api, same(active));
        expect(slow.calls, ['GET /status']);
        expect(polling.isRefreshing, isFalse);
        await tester.pump(const Duration(seconds: 2));
        await refresh();
        expect(readings.last.client, same(active));
        await polling.api!.request('/media', method: 'POST');
        expect(
          active.calls.where((call) => call == 'POST /media'),
          hasLength(1),
        );
        slow.pending!.complete({'pcName': 'PC'});
        await tester.pump();
        adopt = false;
        await refresh();
        expect(polling.api, same(active));
        adopt = true;
        await refresh();
        expect(polling.api, same(slow));
        expect(active.closed, isTrue);
        expect(slow.calls.where((call) => call.startsWith('POST')), isEmpty);
        current = false;
        polling.dispose();
      },
    );
  }

  testWidgets(
    'A stale preferred-route result is discarded after selection changes',
    (tester) async {
      final profile = PcProfile(
        'PC',
        'https://192.168.1.10:45831',
        'a' * 64,
        'test-token',
        tailscaleAddress: 'https://100.80.90.100:45831',
      );
      final active = ControlledApi(
        profile.atAddress(profile.tailscaleEndpoint!),
      );
      final slow = ControlledApi(profile)
        ..pending = Completer<Map<String, dynamic>>();
      var calls = 0;
      final polling = PcConnectionPolling(
        createApi: (p) {
          if (isTailscaleAddress(p.address)) return active;
          return calls++ == 0
              ? (ControlledApi(p)..error = const SocketException('Offline'))
              : slow;
        },
      );
      var current = true;
      await polling.refresh(
        profile,
        [],
        isCurrent: () => current,
        canAdoptConnection: () => true,
        onReconnecting: () {},
        onStatus: (_) async => false,
        onDevices: (_) {},
        onFailure: (error) => fail('$error'),
      );
      current = false;
      polling.disconnect();
      expect(slow.closed, isTrue);
      slow.pending!.complete({'pcName': 'Wrong selection'});
      await tester.pump();
      expect(polling.api, isNull);
      polling.dispose();
    },
  );

  testWidgets(
    'Preferred-route revocation closes fallback instead of bypassing rejection',
    (tester) async {
      final profile = PcProfile(
        'PC',
        'https://192.168.1.10:45831',
        'a' * 64,
        'test-token',
        tailscaleAddress: 'https://100.80.90.100:45831',
      );
      final active = ControlledApi(
        profile.atAddress(profile.tailscaleEndpoint!),
      );
      var calls = 0;
      final polling = PcConnectionPolling(
        createApi: (p) {
          if (isTailscaleAddress(p.address)) return active;
          return ControlledApi(p)
            ..error = calls++ == 0
                ? const SocketException('Offline')
                : PcApiException(401, 'Revoked');
        },
      );
      Object? failure;
      Future<void> refresh() => polling.refresh(
        profile,
        [],
        isCurrent: () => true,
        canAdoptConnection: () => true,
        onReconnecting: () {},
        onStatus: (_) async => false,
        onDevices: (_) {},
        onFailure: (error) => failure = error,
      );
      await refresh();
      await tester.pump();
      await refresh();
      expect(failure, isA<PcApiException>());
      expect((failure as PcApiException).statusCode, 401);
      expect(polling.api, isNull);
      expect(active.closed, isTrue);
      polling.dispose();
    },
  );

  test(
    'a superseded status poll releases its client before publication',
    () async {
      const profile = PcProfile(
        'First PC',
        'https://192.168.1.10:45831',
        'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
        'fixture-token',
      );
      final pending = PendingStatusApi(profile);
      final polling = PcConnectionPolling(createApi: (_) => pending);
      addTearDown(polling.dispose);

      var isCurrent = true;
      final refresh = polling.refresh(
        profile,
        const [],
        isCurrent: () => isCurrent,
        canAdoptConnection: () => true,
        onReconnecting: () => fail('Unexpected reconnect'),
        onStatus: (_) async => fail('Superseded status was published'),
        onDevices: (_) => fail('Superseded device lists were published'),
        onFailure: (error) => fail('Unexpected failure: $error'),
      );
      expect(polling.isRefreshing, isTrue);
      await polling.refresh(
        profile,
        const [],
        isCurrent: () => true,
        canAdoptConnection: () => true,
        onReconnecting: () => fail('Overlapping refresh'),
        onStatus: (_) async => fail('Overlapping refresh'),
        onDevices: (_) => fail('Overlapping refresh'),
        onFailure: (_) => fail('Overlapping refresh'),
      );
      expect(polling.isRefreshing, isTrue);
      isCurrent = false;
      polling.disconnect();
      pending.status.complete({'pcName': profile.name});
      await refresh;

      expect(pending.closed, isTrue);
      expect(polling.api, isNull);
      expect(polling.isRefreshing, isFalse);
    },
  );
}

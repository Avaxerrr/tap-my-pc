import 'dart:async';
import 'dart:io';
import 'package:flutter_test/flutter_test.dart';
import 'package:tapmypc_mobile/connection.dart';
import 'package:tapmypc_mobile/connection_polling.dart';
import 'package:tapmypc_mobile/connection_sessions.dart';

class SessionApi extends PcApi {
  SessionApi(super.profile);
  final calls = <String>[];
  Object? error;
  Completer<Map<String, dynamic>>? pending;
  bool closed = false;
  @override
  Future<dynamic> request(
    String path, {
    String method = 'GET',
    Object? body,
  }) async {
    calls.add('$method $path');
    if (error != null) throw error!;
    if (path == '/status') {
      if (pending != null) return pending!.future;
      return {
        'pcName': profile.name,
        'audio': {'volume': 35},
      };
    }
    return [path];
  }

  @override
  void close() {
    closed = true;
    super.close();
  }
}

PcProfile pc(int i) => PcProfile(
  'PC $i',
  'https://192.168.1.${i + 10}:45831',
  i.toString().padLeft(64, '0'),
  'test-token-$i',
);
Future<void> read(
  PcConnectionPolling session,
  PcProfile profile, {
  bool devices = false,
  Set<String>? paths,
  void Function(Object)? onFailure,
}) => session.refresh(
  profile,
  [],
  isCurrent: () => true,
  canAdoptConnection: () => true,
  onReconnecting: () => fail('HTTP response must not trigger route recovery'),
  onStatus: (_) async => devices,
  onDevices: (_) {},
  onFailure: onFailure ?? (e) => fail('$e'),
  devicePaths: paths,
);

void main() {
  test(
    'Switching retains distinct authenticated sessions and device lists',
    () async {
      final clients = <SessionApi>[];
      final sessions = PcConnectionSessions(
        createApi: (p) {
          final api = SessionApi(p);
          clients.add(api);
          return api;
        },
      );
      final first = sessions.activate(pc(1));
      await read(first, pc(1), devices: true);
      final second = sessions.activate(pc(2));
      await read(second, pc(2), devices: true);
      expect(sessions.activate(pc(1)), same(first));
      expect(first.api, same(clients.first));
      expect(first.cachedStatus!['pcName'], 'PC 1');
      expect(first.cachedDevices!.outputs, ['/audio/outputs']);
      expect(first.recentlyVerified, isTrue);
      expect(clients, hasLength(2));
      expect(clients.every((a) => !a.closed), isTrue);
      sessions.clear();
      expect(clients.every((a) => a.closed), isTrue);
    },
  );
  test(
    'Background verification is reused on selection, not thrown away',
    () async {
      final client = SessionApi(pc(1));
      final sessions = PcConnectionSessions(createApi: (_) => client);
      final background = sessions.forProfile(pc(1));
      await background.probe(pc(1), [], (_) async {});
      final selected = sessions.activate(pc(1));
      expect(selected.api, same(client));
      expect(selected.recentlyVerified, isTrue);
      expect(client.closed, isFalse);
      sessions.clear();
    },
  );
  test(
    'Session capacity preserves selected PC and closes evicted clients',
    () async {
      final clients = <SessionApi>[];
      final sessions = PcConnectionSessions(
        createApi: (p) {
          final api = SessionApi(p);
          clients.add(api);
          return api;
        },
      );
      final selected = sessions.activate(pc(1));
      await read(selected, pc(1));
      for (var i = 2; i <= 8; i++) {
        await read(sessions.forProfile(pc(i)), pc(i));
      }
      expect(selected.api, same(clients.first));
      expect(clients.where((a) => !a.closed), hasLength(4));
      sessions.clear();
      expect(clients.every((a) => a.closed), isTrue);
    },
  );
  test(
    'Credential or connection-mode changes invalidate retained connection',
    () async {
      final clients = <SessionApi>[];
      final sessions = PcConnectionSessions(
        createApi: (p) {
          final api = SessionApi(p);
          clients.add(api);
          return api;
        },
      );
      await read(sessions.activate(pc(1)), pc(1));
      final changed = pc(1).withToken('new-credential');
      expect(sessions.activate(changed).api, isNull);
      expect(clients.first.closed, isTrue);
      await read(sessions.activate(changed), changed);
      expect(
        sessions.activate(changed.withConnectionMode('tailscale')).api,
        isNull,
      );
      expect(clients.last.closed, isTrue);
      sessions.clear();
    },
  );
  test(
    'HTTP 429 preserves verified connection, suppresses polling, never replays action',
    () async {
      final client = SessionApi(pc(1));
      final session = PcConnectionPolling(createApi: (_) => client);
      await read(session, pc(1));
      client.error = PcApiException(
        429,
        'Limited',
        retryAfter: const Duration(seconds: 1),
      );
      Object? failure;
      await read(session, pc(1), onFailure: (e) => failure = e);
      expect(failure, isA<PcApiException>());
      expect(session.api, same(client));
      expect(client.closed, isFalse);
      expect(session.cachedStatus, isNotNull);
      final calls = client.calls.length;
      await read(session, pc(1));
      expect(client.calls, hasLength(calls));
      client.error = null;
      await Future<void>.delayed(const Duration(milliseconds: 1050));
      await read(session, pc(1));
      expect(client.calls.length, calls + 1);
      expect(client.calls.every((c) => c == 'GET /status'), isTrue);
      session.dispose();
    },
  );
  test(
    'Targeted output refresh keeps monitors and shortcuts without reading them',
    () async {
      final client = SessionApi(pc(1));
      final session = PcConnectionPolling(createApi: (_) => client);
      await read(session, pc(1), devices: true);
      client.calls.clear();
      await read(session, pc(1), devices: true, paths: {'/audio/outputs'});
      expect(client.calls, ['GET /status', 'GET /audio/outputs']);
      expect(session.cachedDevices!.monitors, ['/monitors']);
      expect(session.cachedDevices!.shortcuts, ['/shortcuts']);
      session.dispose();
    },
  );
  test(
    'Eviction while a background status is pending closes its late connection',
    () async {
      final client = SessionApi(pc(1))
        ..pending = Completer<Map<String, dynamic>>();
      final sessions = PcConnectionSessions(createApi: (_) => client);
      final session = sessions.forProfile(pc(1));
      var callbacks = 0;
      final pending = session.probe(pc(1), [], (_) async {
        callbacks++;
      });
      expect(session.isRefreshing, isTrue);
      final idle = session.whenIdle;
      sessions.clear();
      client.pending!.complete({'pcName': 'Late response'});
      await pending;
      await idle;
      expect(client.closed, isTrue);
      expect(session.api, isNull);
      expect(session.cachedStatus, isNull);
      expect(callbacks, 0);
      expect(session.isRefreshing, isFalse);
    },
  );
  test(
    'Background recovery retains a healthy replacement after its own transport reset',
    () async {
      final original = SessionApi(pc(1));
      final alternate = SessionApi(
        pc(1).atAddress('https://192.168.1.250:45831'),
      );
      final session = PcConnectionPolling(
        createApi: (p) =>
            p.address == alternate.profile.address ? alternate : original,
      );
      var verified = 0;
      await session.probe(pc(1), [], (_) async {
        verified++;
      });
      original.error = const SocketException('Link lost');
      await session.probe(pc(1), [alternate.profile.address], (_) async {
        verified++;
      });
      expect(verified, 2);
      expect(session.api, same(alternate));
      expect(original.closed, isTrue);
      expect(alternate.closed, isFalse);
      expect(session.recentlyVerified, isTrue);
      session.dispose();
    },
  );
}

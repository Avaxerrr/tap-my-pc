import 'dart:async';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:tapmypc_mobile/connection.dart';
import 'package:tapmypc_mobile/pc_stats_cache.dart';
import 'package:tapmypc_mobile/ui/stats_panel.dart';

Map<String, dynamic> reading(String value) => {
  'stale': false,
  'snapshot': {
    'generatedAtUtc': DateTime.now().toUtc().toIso8601String(),
    'refreshIntervalMs': 2000,
    'metrics': [
      {
        'label': 'CPU Load',
        'group': 'CPU',
        'value': value,
        'available': true,
        'defaultVisible': true,
      },
    ],
  },
};

class StatsApi extends PcApi {
  StatsApi(String pin)
    : super(PcProfile('PC', 'https://192.0.2.1:45831', pin * 64, 'token'));
  Completer<Map<String, dynamic>>? pending;
  String value = '11%';
  int calls = 0;
  @override
  Future<dynamic> request(
    String path, {
    String method = 'GET',
    Object? body,
  }) async {
    expect(path, '/monitoring');
    calls++;
    return pending?.future ?? reading(value);
  }
}

void main() {
  testWidgets(
    'Switch immediately shows the target cache and ignores a late response from the previous PC',
    (tester) async {
      final a = StatsApi('a'), b = StatsApi('b')..value = '82%';
      final ca = PcStatsCache(), cb = PcStatsCache();
      await ca.fetch(a);
      await cb.fetch(b);
      a.pending = Completer<Map<String, dynamic>>();
      b.pending = Completer<Map<String, dynamic>>();
      Widget view(StatsApi api, PcStatsCache cache) => MaterialApp(
        home: Scaffold(
          body: StatsPanel(api: api, cache: cache),
        ),
      );
      await tester.pumpWidget(view(a, ca));
      expect(find.text('11%'), findsOneWidget);
      await tester.pumpWidget(view(b, cb));
      expect(find.text('82%'), findsOneWidget);
      expect(find.text('11%'), findsNothing);
      a.pending!.complete(reading('99%'));
      await tester.pump();
      expect(find.text('82%'), findsOneWidget);
      expect(find.text('99%'), findsNothing);
      b.pending!.complete(reading('83%'));
      await tester.pumpAndSettle();
      expect(find.text('83%'), findsOneWidget);
      await tester.pumpWidget(const SizedBox.shrink());
      a.close();
      b.close();
    },
  );
  test(
    'Concurrent read consumers share a fetch and invalidation rejects its late cache write',
    () async {
      final api = StatsApi('a')..pending = Completer<Map<String, dynamic>>();
      final cache = PcStatsCache();
      final first = cache.fetch(api), second = cache.fetch(api);
      expect(identical(first, second), isTrue);
      expect(api.calls, 1);
      cache.invalidate();
      api.pending!.complete(reading('late'));
      await first;
      await second;
      expect(cache.response, isNull);
      api.close();
    },
  );
}

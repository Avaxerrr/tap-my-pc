import 'connection.dart';

/// Last known readings and one in-flight read, owned by one authenticated PC session.
class PcStatsCache {
  Map<String, dynamic>? response;
  DateTime? receivedAt;
  Future<Map<String, dynamic>>? _pending;
  PcApi? _client;
  int _generation = 0;
  bool fresh(Duration age) =>
      receivedAt != null && DateTime.now().difference(receivedAt!) < age;
  Future<Map<String, dynamic>> fetch(PcApi client) {
    if (identical(client, _client) && _pending != null) return _pending!;
    final generation = ++_generation;
    _client = client;
    final future = _read(client, generation);
    _pending = future;
    return future;
  }

  Future<Map<String, dynamic>> _read(PcApi client, int generation) async {
    try {
      final result = Map<String, dynamic>.from(
        await client.request('/monitoring') as Map,
      );
      if (generation == _generation) {
        response = result['snapshot'] is Map || response == null
            ? result
            : {...result, 'snapshot': response!['snapshot'], 'stale': true};
        receivedAt = DateTime.now();
      }
      return result;
    } finally {
      if (generation == _generation) {
        _pending = null;
        _client = null;
      }
    }
  }

  void invalidate() {
    _generation++;
    _pending = null;
    _client = null;
  }
}

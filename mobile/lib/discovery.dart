import 'package:flutter/services.dart';

/// Native NSD returns address hints, never authentication decisions.
class PcDiscovery {
  static const _channel = EventChannel('dev.tapmypc/discovery');
  static const _control = MethodChannel('dev.tapmypc/discovery_control');

  Future<void> refresh() async {
    try {
      await _control.invokeMethod<void>('refresh');
    } on PlatformException {
      // Saved verified routes remain usable without multicast discovery.
    } on MissingPluginException {
      // Platforms without native discovery use saved routes.
    }
  }

  static final _events = _channel
      .receiveBroadcastStream()
      .where((event) => event is Map)
      .map((event) => event as Map<dynamic, dynamic>);
  Stream<Map<dynamic, dynamic>> get events => _events;
}

/// Foreground discovery hints expire unless rediscovered or learned through authenticated status.
class PcDiscoveryCandidates {
  final DateTime Function() now;
  final _hints = <String, Map<String, DateTime>>{};
  PcDiscoveryCandidates({DateTime Function()? now}) : now = now ?? DateTime.now;

  void record(String identity, String address) {
    final entries = _hints.putIfAbsent(identity, () => {});
    entries.remove(address);
    entries[address] = now();
    while (entries.length > 4) {
      entries.remove(entries.keys.first);
    }
  }

  List<String> addresses(String identity) {
    final entries = _hints[identity];
    if (entries == null) return [];
    final cutoff = now().subtract(const Duration(minutes: 5));
    entries.removeWhere((_, seen) => !seen.isAfter(cutoff));
    return entries.keys.toList().reversed.toList();
  }
}

import 'connection.dart';
import 'connection_polling.dart';

/// Bounded foreground connections, independent of the PC currently displayed.
class PcConnectionSessions {
  final PcApi Function(PcProfile) createApi;
  final Map<
    String,
    ({PcProfile profile, PcConnectionPolling polling, DateTime used})
  >
  _entries = {};
  String? _selected;
  PcConnectionSessions({required this.createApi});

  PcConnectionPolling forProfile(PcProfile profile) {
    final key = normalizePin(profile.pin);
    final old = _entries[key];
    if (old != null &&
        (old.profile.token != profile.token ||
            (old.profile.keyPin != null &&
                old.profile.keyPin != profile.keyPin) ||
            old.profile.connectionMode != profile.connectionMode)) {
      forget(profile.pin);
    }
    prune();
    if (!_entries.containsKey(key) && _entries.length >= 4) {
      final victim = _entries.keys.firstWhere((k) => k != _selected);
      forget(victim);
    }
    final polling =
        _entries[key]?.polling ?? PcConnectionPolling(createApi: createApi);
    _entries[key] = (profile: profile, polling: polling, used: DateTime.now());
    return polling;
  }

  PcConnectionPolling activate(PcProfile profile) {
    _selected = normalizePin(profile.pin);
    for (final entry in _entries.entries) {
      // RFCOMM is expensive and is not retained for an unselected PC.
      if (entry.key != _selected &&
          entry.value.polling.api?.isBluetooth == true) {
        entry.value.polling.disconnect();
      }
    }
    return forProfile(profile);
  }

  bool owns(String pin, PcConnectionPolling polling) =>
      identical(_entries[normalizePin(pin)]?.polling, polling);

  void prune() {
    final expired = _entries.entries
        .where(
          (e) =>
              e.key != _selected &&
              DateTime.now().difference(e.value.used) >
                  const Duration(seconds: 30),
        )
        .map((e) => e.key)
        .toList();
    for (final key in expired) {
      forget(key);
    }
  }

  void forget(String pin) =>
      _entries.remove(normalizePin(pin))?.polling.dispose();
  void clear() {
    for (final entry in _entries.values) {
      entry.polling.dispose();
    }
    _entries.clear();
  }
}

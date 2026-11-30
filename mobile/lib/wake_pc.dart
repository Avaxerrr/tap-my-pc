import 'connection.dart';
import 'wake_relay.dart';

/// The saved wake path is explicit and independent of live PC transport recovery.
Future<void> wakePc(
  PcProfile profile, {
  WakeRelayStore relays = const WakeRelayStore(),
  RecoveryGatewayRelay client = const RecoveryGatewayRelay(),
}) async {
  final binding = profile.wakeRelay;
  if (binding != null) {
    final saved = await relays.load();
    final relay = saved.where((r) => r.id == binding.relayId).firstOrNull;
    if (relay == null) {
      throw const WakeRelayException(
        'The saved wake relay is unavailable. Configure Wake relay in Settings.',
      );
    }
    try {
      relayMac(binding.mac);
    } on FormatException {
      throw const WakeRelayException(
        'Check the saved relay target in Settings.',
      );
    }
    await client.send(relay, binding.mac);
    return;
  }
  final local = profile.effectiveWakeOnLan;
  if (local == null) {
    throw const WakeRelayException(
      'Set up local Wake-on-LAN or a wake relay in Settings.',
    );
  }
  await local.send();
}

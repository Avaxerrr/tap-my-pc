import 'connection.dart';
import 'wake_relay.dart';
import 'secure_wake_relay.dart';

/// The saved wake path is explicit and independent of live PC transport recovery.
Future<void> wakePc(
  PcProfile profile, {
  WakeRelayStore relays = const WakeRelayStore(),
  RecoveryGatewayRelay client = const RecoveryGatewayRelay(),
  SecureWakeRelay secureClient = const SecureWakeRelay(),
}) async {
  final binding = profile.wakeRelay;
  if (binding != null && !binding.localOnly) {
    final saved = await relays.load();
    final relay = saved.where((r) => r.id == binding.relayId).firstOrNull;
    if (relay == null) {
      throw const WakeRelayException(
        'The saved wake device is unavailable. Configure Wake PC in Settings.',
      );
    }
    try {
      relayMac(binding.mac);
    } on FormatException {
      throw const WakeRelayException(
        'Check the saved wake device target in Settings.',
      );
    }
    if (relay.isSecure) {
      await secureClient.send(relay, binding.mac);
    } else {
      await client.send(relay, binding.mac);
    }
    return;
  }
  final local = profile.effectiveWakeOnLan;
  if (local == null) {
    throw const WakeRelayException('Configure Wake PC in Settings.');
  }
  await local.send();
}

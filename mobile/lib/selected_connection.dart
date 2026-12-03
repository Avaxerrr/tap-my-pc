import 'dart:io';
import 'dart:async';
import 'connection_diagnostics.dart';
import 'connection.dart';
import 'bluetooth_connection.dart';

List<String> selectedNetworkAddresses(
  PcProfile profile,
  Iterable<String> addresses, {
  Set<String> excludedAddresses = const {},
}) {
  final local = {
    ...addresses.where((a) => !isTailscaleAddress(a)).take(2),
    if (profile.localEndpoint != null) profile.localEndpoint!,
    ...localRecoveryCandidates(profile.localCandidates),
  }.where((a) => !excludedAddresses.contains(a)).take(4);
  final tail = [
    if (profile.tailscaleEndpoint != null) profile.tailscaleEndpoint!,
  ].where((a) => !excludedAddresses.contains(a));
  return switch (profile.connectionMode) {
    'local' || 'wifi' => local.toList(),
    'tailscale' => tail.toList(),
    'bluetooth' => [],
    _ => [...local, ...tail],
  };
}

Future<VerifiedPcConnection> connectSelectedPc(
  PcProfile profile,
  Iterable<String> addresses, {
  PcApi Function(PcProfile) wifi = PcApi.new,
  PcApi Function(PcProfile) bluetooth = BluetoothPcApi.new,
  PcApi? activeApi,
  Set<String> excludedAddresses = const {},
}) async {
  final mode = profile.connectionMode;
  ConnectionDiagnostics.record(
    'Recovery',
    'Checking saved PC routes ($mode)',
    detail: true,
  );
  final network = selectedNetworkAddresses(
    profile,
    addresses,
    excludedAddresses: excludedAddresses,
  );
  final samePc =
      activeApi != null &&
      activeApi.profile.pin == profile.pin &&
      activeApi.profile.token == profile.token &&
      activeApi.profile.keyPin == profile.keyPin;
  Object? failure;
  if (mode != 'bluetooth') {
    try {
      return await reconnectPc(
        profile,
        network,
        createApi: (candidate) =>
            samePc &&
                !activeApi.isBluetooth &&
                activeApi.profile.address == candidate.address
            ? activeApi
            : wifi(candidate),
      );
    } catch (error) {
      if (error is PcApiException &&
          (error.statusCode == 401 || error.statusCode == 429)) {
        rethrow;
      }
      failure = error;
      if (mode != 'auto') {
        if (network.isEmpty) {
          throw FormatException(
            mode == 'tailscale'
                ? 'Set up the Tailscale address in Connection settings.'
                : 'Set up a local address or connect to the PC local network.',
          );
        }
        rethrow;
      }
    }
  }
  if (profile.bluetoothAddress == null) {
    if (failure != null) throw failure;
    throw const FormatException(
      'Connect over a network once to learn this PC’s Bluetooth connection.',
    );
  }
  // Reuse a healthy active RFCOMM stream when only probing for a better network route.
  final client = samePc && activeApi.isBluetooth
      ? activeApi
      : bluetooth(profile);
  try {
    final status = Map<String, dynamic>.from(
      await client.request('/status').timeout(const Duration(seconds: 25)),
    );
    return VerifiedPcConnection(
      client.verifiedProfile.withNetworkHints(status['networkConnection']),
      client,
      status,
    );
  } catch (error) {
    client.close();
    if (error is PcApiException &&
        (error.statusCode == 401 || error.statusCode == 429)) {
      rethrow;
    }
    if (failure != null) {
      throw const SocketException(
        'Local network, Tailscale and Bluetooth are unavailable. Check the PC and Connection settings.',
      );
    }
    rethrow;
  }
}

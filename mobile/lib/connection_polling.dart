import 'dart:async';

import 'connection.dart';
import 'selected_connection.dart';
import 'bluetooth_connection.dart';
import 'connection_diagnostics.dart';

typedef PcStatusReading = ({
  PcApi client,
  Map<String, dynamic> status,
  PcProfile? recoveredProfile,
});

typedef PcDeviceLists = ({
  List<dynamic> outputs,
  List<dynamic> monitors,
  List<dynamic> shortcuts,
  Map<String, String> errors,
});

/// Owns the polling cadence and the API connection that commands can use.
class PcConnectionPolling {
  final PcApi Function(PcProfile) createApi;
  final PcApi Function(PcProfile) createBluetooth;
  PcApi? _upgradeApi;
  VerifiedPcConnection? _upgrade;
  PcApiException? _upgradeRejection;
  int _generation = 0, _upgradeCursor = 0, _lastUpgradeTick = -1;
  PcApi? _api;
  Timer? _timer;
  int _ticks = 0;
  bool _refreshing = false;

  PcConnectionPolling({
    required this.createApi,
    this.createBluetooth = BluetoothPcApi.new,
  });

  PcApi? get api => _api;
  bool get isRefreshing => _refreshing;

  void start(void Function(bool retryTick) onTick) {
    _timer = Timer.periodic(const Duration(seconds: 2), (_) {
      onTick(++_ticks % 5 == 0);
    });
  }

  Future<void> refresh(
    PcProfile profile,
    Iterable<String> addresses, {
    required bool Function() isCurrent,
    required bool Function() canAdoptConnection,
    required void Function() onReconnecting,
    required Future<bool> Function(PcStatusReading reading) onStatus,
    required void Function(PcDeviceLists lists) onDevices,
    required void Function(Object error) onFailure,
  }) async {
    if (_refreshing) return;
    final client = _api;
    _refreshing = true;
    try {
      Map<String, dynamic> status;
      VerifiedPcConnection? recovered;
      if (_upgradeRejection case final rejection?) {
        _upgradeRejection = null;
        throw rejection;
      }
      if (_upgrade != null && canAdoptConnection()) {
        recovered = _upgrade;
        _upgrade = null;
        status = recovered!.status;
      } else if (client == null) {
        recovered = await connectSelectedPc(
          profile,
          addresses,
          wifi: createApi,
          bluetooth: createBluetooth,
        );
        status = recovered.status;
      } else {
        try {
          status = Map<String, dynamic>.from(
            await client
                .request('/status')
                .timeout(
                  Duration(
                    seconds: client.isBluetooth
                        ? 25
                        : isTailscaleAddress(client.profile.address)
                        ? 8
                        : 4,
                  ),
                ),
          );
        } catch (error) {
          if (!isCurrent()) return;
          disconnect();
          if (error is PcApiException && error.statusCode == 401) rethrow;
          onReconnecting();
          recovered = await connectSelectedPc(
            profile,
            addresses,
            wifi: createApi,
            bluetooth: createBluetooth,
            excludedAddresses: client.isBluetooth
                ? {}
                : {client.profile.address},
          );
          status = recovered.status;
        }
      }

      if (recovered != null) {
        if (!isCurrent() || !canAdoptConnection()) {
          if (!identical(recovered.api, _api)) recovered.api.close();
          return;
        }
        if (!identical(_api, recovered.api)) _api?.close();
        _api = recovered.api;
      }

      if (!isCurrent()) return;
      final active = _api!;
      final loadDevices = await onStatus((
        client: active,
        status: status,
        recoveredProfile: recovered?.profile,
      ));
      if (isCurrent()) {
        _checkPreferredRoute(profile, addresses, active, isCurrent);
      }
      if (loadDevices) {
        final lists = await _loadDevices(active);
        if (isCurrent()) onDevices(lists);
      }
    } catch (error) {
      if (isCurrent()) {
        disconnect();
        onFailure(error);
      }
    } finally {
      _refreshing = false;
    }
  }

  void _checkPreferredRoute(
    PcProfile profile,
    Iterable<String> addresses,
    PcApi active,
    bool Function() isCurrent,
  ) {
    if (profile.connectionMode != 'auto' ||
        active.transportLabel == 'Local network' ||
        _ticks % 5 != 0 ||
        _lastUpgradeTick == _ticks ||
        _upgradeApi != null ||
        _upgrade != null) {
      return;
    }
    _lastUpgradeTick = _ticks;
    final higher = selectedNetworkAddresses(profile, addresses)
        .where(
          (address) =>
              active.isBluetooth ||
              (!isTailscaleAddress(address) &&
                  address != active.profile.address),
        )
        .toList();
    if (higher.isEmpty) return;
    final address = higher[_upgradeCursor++ % higher.length];
    final generation = _generation;
    PcApi probe;
    try {
      probe = createApi(profile.atAddress(address));
    } catch (_) {
      return;
    }
    // Test clients may deliberately return a shared instance; never take ownership of it.
    if (identical(probe, active)) return;
    _upgradeApi = probe;
    ConnectionDiagnostics.record(
      'Recovery',
      'Checking preferred route $address while keeping ${active.transportLabel}',
      detail: true,
    );
    unawaited(() async {
      var retained = false;
      try {
        final status = Map<String, dynamic>.from(
          await probe
              .request('/status')
              .timeout(Duration(seconds: isTailscaleAddress(address) ? 8 : 4)),
        );
        if (generation == _generation &&
            identical(_api, active) &&
            isCurrent()) {
          _upgrade = VerifiedPcConnection(
            probe.verifiedProfile.withNetworkHints(status['networkConnection']),
            probe,
            status,
          );
          retained = true;
        }
      } catch (error) {
        if (generation == _generation &&
            identical(_api, active) &&
            isCurrent() &&
            error is PcApiException &&
            error.statusCode == 401) {
          _upgradeRejection = error;
        }
      } finally {
        if (!retained) probe.close();
        if (identical(_upgradeApi, probe)) _upgradeApi = null;
      }
    }());
  }

  Future<PcDeviceLists> _loadDevices(PcApi client) async {
    final errors = <String, String>{};
    Future<List<dynamic>> load(String path, String label) async {
      try {
        return await client.request(path) as List<dynamic>;
      } catch (error) {
        // A revoked credential invalidates connectivity, even on an optional read.
        if (error is PcApiException && error.statusCode == 401) rethrow;
        final detail = error is PcApiException
            ? ' (HTTP ${error.statusCode})'
            : '';
        errors[path] = '$label could not be loaded$detail. Pull to refresh.';
        return [];
      }
    }

    final lists = await Future.wait([
      load('/audio/outputs', 'Audio outputs'),
      load('/monitors', 'Individual display controls'),
      load('/shortcuts', 'Shortcuts'),
    ]);
    return (
      outputs: lists[0],
      monitors: lists[1],
      shortcuts: lists[2],
      errors: errors,
    );
  }

  Future<void> probe(
    PcProfile profile,
    Iterable<String> addresses,
    Future<void> Function(VerifiedPcConnection) onVerified,
  ) async {
    final connection = await connectSelectedPc(profile, addresses);
    try {
      await onVerified(connection);
    } finally {
      connection.api.close();
    }
  }

  void disconnect() {
    _generation++;
    _api?.close();
    _api = null;
    _upgradeApi?.close();
    _upgradeApi = null;
    _upgrade?.api.close();
    _upgrade = null;
    _upgradeRejection = null;
    _upgradeCursor = 0;
    _lastUpgradeTick = -1;
  }

  void dispose() {
    _timer?.cancel();
    disconnect();
  }
}

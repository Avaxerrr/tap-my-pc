import 'dart:async';

import 'connection.dart';
import 'pc_stats_cache.dart';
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
  int _lifetime = 0;
  final stats = PcStatsCache();
  Timer? _timer;
  int _ticks = 0;
  bool _refreshing = false;
  Completer<void>? _idle;
  Future<void> get whenIdle => _idle?.future ?? Future<void>.value();
  Map<String, dynamic>? cachedStatus;
  PcDeviceLists? cachedDevices;
  DateTime? verifiedAt, retryAt;
  bool get recentlyVerified =>
      _api != null &&
      verifiedAt != null &&
      DateTime.now().difference(verifiedAt!) < const Duration(seconds: 10);
  Duration get retryRemaining {
    final remaining = retryAt?.difference(DateTime.now()) ?? Duration.zero;
    return remaining.isNegative ? Duration.zero : remaining;
  }

  void rateLimited(PcApiException error) {
    retryAt = DateTime.now().add(
      error.retryAfter ?? const Duration(seconds: 60),
    );
  }

  bool tick() => ++_ticks % 5 == 0;

  PcConnectionPolling({
    required this.createApi,
    this.createBluetooth = BluetoothPcApi.new,
  });

  PcApi? get api => _api;
  bool get isRefreshing => _refreshing;

  void start(void Function(bool retryTick) onTick) {
    _timer = Timer.periodic(const Duration(seconds: 2), (_) {
      onTick(tick());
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
    Set<String>? devicePaths,
  }) async {
    if (_refreshing || retryRemaining > Duration.zero) return;
    final lifetime = _lifetime;
    bool current() => lifetime == _lifetime && isCurrent();
    final client = _api;
    _refreshing = true;
    final completion = _idle = Completer<void>();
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
          if (!current()) return;
          if (error is PcApiException) rethrow;
          _resetTransport();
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
        if (!current() || !canAdoptConnection()) {
          if (!identical(recovered.api, _api)) recovered.api.close();
          return;
        }
        if (!identical(_api, recovered.api)) _api?.close();
        _api = recovered.api;
      }

      if (!current()) return;
      final active = _api!;
      cachedStatus = Map<String, dynamic>.from(status);
      verifiedAt = DateTime.now();
      final loadDevices = await onStatus((
        client: active,
        status: status,
        recoveredProfile: recovered?.profile,
      ));
      if (current()) {
        _checkPreferredRoute(profile, addresses, active, current);
      }
      if (loadDevices) {
        final lists = await _loadDevices(active, paths: devicePaths);
        if (current()) {
          cachedDevices = lists;
          onDevices(lists);
        }
      }
    } catch (error) {
      if (current()) {
        if (error is PcApiException && error.statusCode != 401) {
          if (error.statusCode == 429) rateLimited(error);
        } else {
          disconnect(
            clearReadings: error is PcApiException && error.statusCode == 401,
          );
        }
        onFailure(error);
      }
    } finally {
      _refreshing = false;
      completion.complete();
      if (identical(_idle, completion)) _idle = null;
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

  Future<PcDeviceLists> _loadDevices(PcApi client, {Set<String>? paths}) async {
    final previous = cachedDevices;
    final errors = <String, String>{...?previous?.errors};
    Future<List<dynamic>> load(String path, String label) async {
      if (paths != null && previous != null && !paths.contains(path)) {
        return switch (path) {
          '/audio/outputs' => previous.outputs,
          '/monitors' => previous.monitors,
          _ => previous.shortcuts,
        };
      }
      try {
        final result = await client.request(path) as List<dynamic>;
        errors.remove(path);
        return result;
      } catch (error) {
        // A revoked credential invalidates connectivity, even on an optional read.
        if (error is PcApiException &&
            (error.statusCode == 401 || error.statusCode == 429)) {
          rethrow;
        }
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
    final generation = _lifetime;
    await refresh(
      profile,
      addresses,
      isCurrent: () => generation == _lifetime,
      canAdoptConnection: () => true,
      onReconnecting: () {},
      onStatus: (reading) async {
        await onVerified(
          VerifiedPcConnection(
            reading.recoveredProfile ?? reading.client.verifiedProfile,
            reading.client,
            reading.status,
          ),
        );
        return false;
      },
      onDevices: (_) {},
      onFailure: (error) =>
          Error.throwWithStackTrace(error, StackTrace.current),
    );
  }

  void disconnect({bool clearReadings = false}) {
    _lifetime++;
    _resetTransport();
    if (clearReadings) {
      cachedStatus = null;
      cachedDevices = null;
      stats.invalidate();
      stats.response = null;
      stats.receivedAt = null;
    }
  }

  void _resetTransport() {
    _generation++;
    _api?.close();
    _api = null;
    verifiedAt = null;
    retryAt = null;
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
    disconnect(clearReadings: true);
  }
}

import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/foundation.dart' show listEquals;
import 'package:flutter/services.dart';

import '../bluetooth_connection.dart';
import '../connection.dart';
import '../connection_polling.dart';
import '../connection_sessions.dart';
import '../discovery.dart';
import '../connection_diagnostics.dart';
import '../home_screen.dart';
import '../pairing_page.dart';
import '../phone_identity.dart';
import 'connection_dialogs.dart';
import 'remote_dashboard.dart';
import 'remote_desktop_page.dart';
import 'remote_desktop_preferences.dart';
import '../wake_pc.dart';
import '../wake_relay.dart';
import 'wake_pc_editor.dart';

class RemotePage extends StatefulWidget {
  final PcApi Function(PcProfile) createApi;
  const RemotePage({super.key, this.createApi = PcApi.new});
  @override
  State<RemotePage> createState() => _RemotePageState();
}

class _RemotePageState extends State<RemotePage> with WidgetsBindingObserver {
  final store = const ProfileStore();
  final desktopPreferences = RemoteDesktopPreferences();
  List<PcProfile> profiles = [];
  PcProfile? selected;
  late final sessions = PcConnectionSessions(
    createApi: (profile) => widget.createApi(profile),
  );
  PcConnectionPolling get polling => sessions.forProfile(selected!);
  PcApi? get api => selected == null ? null : polling.api;
  Timer? pollTimer, commandRefresh;
  int pollingTicks = 0;
  final pendingDevicePaths = <String>{};
  Map<String, dynamic>? status;
  List<dynamic> outputs = [], monitors = [], shortcuts = [];
  String message = 'Add your first PC to get started.';
  bool busy = false, foreground = true;
  bool editingConnection = false;
  bool awaitingWake = false;
  String appVersion = '';
  String? feedback, lastServerTime;
  bool feedbackError = false;
  Map<String, dynamic>? pendingSnapshot;
  Map<String, String> deviceErrors = {};
  int epoch = 0;
  StreamSubscription<Map<dynamic, dynamic>>? discoverySubscription;
  final candidates = PcDiscoveryCandidates();
  final Map<String, DateTime> verifiedAt = {};
  final Set<String> pairingRequired = {};
  final Set<String> unsavedProfiles = {};
  String discoveryMessage = 'Looking for saved PCs on this network.';
  bool probing = false;
  ValueNotifier<int?>? desktopRevision;
  ValueNotifier<bool?>? desktopAudioPermission;
  bool homeScreenReady = false;
  String? homeDesktopPin;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    homeScreenChannel.setMethodCallHandler((call) async {
      if (call.method == 'desktopRequested') await takeHomeDesktopRequest();
    });
    load();
    loadVersion();
    pollTimer = Timer.periodic(const Duration(seconds: 2), (_) {
      if (!foreground) return;
      sessions.prune();
      if (selected != null) polling.tick();
      final retryTick = ++pollingTicks % 5 == 0;
      refresh(devices: deviceErrors.isNotEmpty && retryTick);
      if (retryTick) {
        probeSaved();
        if (foreground &&
            selected != null &&
            status == null &&
            !editingConnection &&
            !busy) {
          unawaited(PcDiscovery().refresh());
        }
      }
    });
  }

  Future<void> loadVersion() async {
    try {
      final info = await const MethodChannel(
        'dev.tapmypc/app',
      ).invokeMapMethod<String, dynamic>('version');
      if (mounted && info != null) {
        setState(
          () => appVersion = 'v${info['version']} (build ${info['build']})',
        );
      }
    } catch (_) {
      if (mounted) setState(() => appVersion = 'Version unavailable');
    }
  }

  Future<void> load() async {
    try {
      final saved = await store.load();
      if (!mounted) return;
      setState(() => profiles = saved);
      final preferred = await store.lastSelected();
      if (!mounted) return;
      if (saved.isNotEmpty) {
        select(
          saved.where((p) => normalizePin(p.pin) == preferred).firstOrNull ??
              saved.first,
        );
        startDiscovery();
        unawaited(probeSaved());
      } else {
        unawaited(publishHomeShortcuts(null));
      }
      homeScreenReady = true;
      unawaited(takeHomeDesktopRequest());
    } catch (_) {
      if (mounted) {
        setState(
          () => message = 'Could not unlock saved PCs. Try restarting the app.',
        );
      }
    }
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    foreground = state == AppLifecycleState.resumed;
    if (foreground) {
      PhoneIdentity.refresh();
      startDiscovery();
      refresh();
      unawaited(probeSaved());
    } else {
      stopDiscovery();
      if (state == AppLifecycleState.paused ||
          state == AppLifecycleState.detached) {
        epoch++;
        commandRefresh?.cancel();
        pendingDevicePaths.clear();
        sessions.clear();
        status = null;
        busy = false;
      }
    }
  }

  void select(PcProfile profile) {
    homeDesktopPin = null;
    epoch++;
    commandRefresh?.cancel();
    pendingDevicePaths.clear();
    final session = sessions.activate(profile);
    final cached = session.recentlyVerified ? session.cachedStatus : null;
    final lists = session.cachedDevices;
    setState(() {
      selected = profile;
      status = cached;
      pendingSnapshot = null;
      lastServerTime = null;
      awaitingWake = false;
      feedback = null;
      feedbackError = false;
      deviceErrors = {};
      outputs = lists?.outputs ?? [];
      monitors = lists?.monitors ?? [];
      shortcuts = lists?.shortcuts ?? [];
      deviceErrors = lists?.errors ?? {};
      pendingSnapshot = cached?['scheduler']?['pending'];
      lastServerTime = cached?['serverTime'];
      message = cached == null
          ? 'Connecting to ${profile.name}…'
          : 'Connected to ${profile.name} · ${session.api!.transportLabel}';
    });
    unawaited(store.select(profile.pin).catchError((Object _) {}));
    unawaited(publishHomeShortcuts(profile));
    if (session.isRefreshing) {
      final generation = epoch;
      unawaited(
        session.whenIdle.then((_) {
          if (mounted && generation == epoch && foreground) {
            unawaited(refresh(devices: session.cachedDevices == null));
          }
        }),
      );
    } else {
      refresh(devices: lists == null);
    }
  }

  Future<void> refresh({bool devices = false, Set<String>? devicePaths}) async {
    final profile = selected;
    final generation = epoch;
    if (profile == null ||
        editingConnection ||
        busy ||
        polling.isRefreshing ||
        !foreground ||
        pairingRequired.contains(profile.pin)) {
      return;
    }
    final session = polling;
    if (session.retryRemaining > Duration.zero) return;
    final paths = {...pendingDevicePaths, ...?devicePaths};
    pendingDevicePaths.clear();
    await session.refresh(
      profile,
      candidates.addresses(normalizePin(profile.pin)),
      isCurrent: () =>
          mounted && foreground && sessions.owns(profile.pin, session),
      canAdoptConnection: () => generation != epoch || !busy,
      onReconnecting: () {
        if (!mounted || generation != epoch) return;
        setState(() {
          status = null;
          message =
              'Reconnecting to ${profile.name} · checking available connections…';
        });
      },
      onStatus: (reading) =>
          applyPolledStatus(reading, generation, devices || paths.isNotEmpty),
      onDevices: (lists) {
        if (!mounted || generation != epoch) return;
        setState(() {
          outputs = lists.outputs;
          monitors = lists.monitors;
          shortcuts = lists.shortcuts;
          deviceErrors = lists.errors;
        });
      },
      onFailure: (error) {
        if (mounted && generation == epoch) {
          applyPollingFailure(error, generation);
        }
      },
      devicePaths: paths.isEmpty ? null : paths,
    );
  }

  Future<bool> applyPolledStatus(
    PcStatusReading reading,
    int generation,
    bool devices,
  ) async {
    if (reading.recoveredProfile case final recovered?) {
      await rememberVerifiedProfile(recovered, generation);
    }
    if (!mounted || generation != epoch) return false;
    final activeClient = reading.client;
    final next = reading.status;
    var verified = selected!
        .copy(keyPin: activeClient.verifiedProfile.keyPin)
        .withNetworkHints(next['networkConnection']);
    final bluetoothInfo = next['bluetoothConnection'];
    if (bluetoothInfo is Map &&
        bluetoothInfo['address'] is String &&
        bluetoothInfo['serviceId'] == '8cf69287-4d5e-47f1-97c8-0a4ec3b5d290' &&
        RegExp(
          r'^(?:[0-9A-Fa-f]{2}:){5}[0-9A-Fa-f]{2}$',
        ).hasMatch(bluetoothInfo['address'])) {
      verified = verified.withBluetoothAddress(
        (bluetoothInfo['address'] as String).toUpperCase(),
      );
    }
    await rememberVerifiedProfile(
      verified,
      generation,
      network: next['networkConnection'],
    );
    if (!mounted || generation != epoch) return false;
    final revision = next['remoteDesktopRevision'];
    desktopRevision?.value = revision is int ? revision : null;
    if (next['remoteDesktopAudioEnabled'] case final bool allowed) {
      desktopAudioPermission?.value = allowed;
    }
    final loadDevices = devices || status == null;
    // A verified status response establishes connectivity. Optional device
    // lists must not turn a reachable PC into an offline one.
    setState(() {
      status = next;
      if (awaitingWake) {
        awaitingWake = false;
        feedback = '${selected!.name} is back online.';
        feedbackError = false;
      }
      final pending = next['scheduler']?['pending'];
      pendingSnapshot = pending == null
          ? null
          : Map<String, dynamic>.from(pending);
      lastServerTime = next['serverTime'];
      verifiedAt[normalizePin(selected!.pin)] = DateTime.now();
      message =
          'Connected to ${selected!.name} · ${activeClient.transportLabel}${unsavedProfiles.contains(selected!.pin) ? '. Identity storage failed; retrying automatically.' : ''}';
    });
    finishHomeDesktopRequest(generation);
    return loadDevices;
  }

  void applyPollingFailure(Object error, int generation) {
    setState(() {
      if (error is! PcApiException || error.statusCode == 401) status = null;
      if (error is PcApiException && error.statusCode == 401) {
        awaitingWake = false;
        pairingRequired.add(selected!.pin);
        message = 'Pairing required. Scan a new QR on ${selected!.name}.';
      } else {
        message = error is SocketException || error is TimeoutException
            ? 'Could not reach ${selected!.name} using the selected connection mode. Check Connection settings and diagnostics. Router or guest Wi-Fi isolation may block local access.'
            : friendly(error);
      }
    });
    finishHomeDesktopRequest(generation);
  }

  String friendly(Object error) => switch (error) {
    HttpException e => e.message,
    HandshakeException e => e.message,
    FormatException e => e.message,
    PlatformException e => e.message ?? 'Bluetooth is unavailable.',
    _ => error.toString().replaceFirst('Exception: ', ''),
  };
  Future<void> command(String path, String method, Object? body) async {
    if (busy || status == null || api == null) return;
    final generation = epoch;
    final client = api!;
    final session = polling;
    if (session.retryRemaining > Duration.zero) {
      setState(() {
        feedbackError = true;
        feedback =
            'PC is limiting requests. Wait ${session.retryRemaining.inSeconds + 1} seconds. No command was sent.';
      });
      return;
    }
    setState(() {
      busy = true;
      feedback = null;
      feedbackError = false;
    });
    try {
      final result = await client.request(path, method: method, body: body);
      if (!mounted || generation != epoch) return;
      setState(() {
        feedback =
            result['feedback']?['message'] ??
            (method == 'DELETE' ? 'Timer canceled.' : 'Action scheduled.');
        if (method == 'DELETE') pendingSnapshot = null;
      });
    } catch (error) {
      if (error is PcApiException && error.statusCode == 429) {
        session.rateLimited(error);
      }
      if (mounted && generation == epoch) {
        setState(() {
          feedbackError = true;
          feedback = '${friendly(error)} No automatic retry was sent.';
        });
      }
    } finally {
      if (mounted && generation == epoch) {
        setState(() => busy = false);
        if (path == '/audio/output') pendingDevicePaths.add('/audio/outputs');
        if (path.startsWith('/monitors/')) pendingDevicePaths.add('/monitors');
        commandRefresh?.cancel();
        commandRefresh = Timer(const Duration(milliseconds: 200), () {
          if (!mounted || generation != epoch || !foreground) return;
          unawaited(refresh());
        });
      }
    }
  }

  Future<void> setBluetooth(bool enabled) async {
    if (api?.isBluetooth == true) {
      setState(
        () => message =
            'Switch to local network or Tailscale to change the PC’s Bluetooth.',
      );
      return;
    }
    if (busy || selected == null || status == null) return;
    final generation = epoch;
    if (!enabled) {
      final ok = await showDialog<bool>(
        context: context,
        builder: (c) => AlertDialog(
          title: Text('Turn off Bluetooth on ${selected!.name}?'),
          content: const Text(
            'Bluetooth headphones, mice, and keyboards will disconnect.',
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(c),
              child: const Text('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(c, true),
              child: const Text('Turn off'),
            ),
          ],
        ),
      );
      if (ok != true) return;
    }
    if (!mounted || generation != epoch) return;
    if (api?.isBluetooth == true) return;
    await command('/bluetooth', 'PUT', {'enabled': enabled});
  }

  Future<void> power(String action, {int? delay}) async {
    final target = selected;
    if (target == null || status == null || busy) return;
    final destructive = action == 'Shutdown' || action == 'Restart';
    final immediateSupported = status?['supportsImmediatePower'] == true;
    final seconds = delay ?? (destructive ? 10 : (immediateSupported ? 0 : 3));
    final label = action == 'Shutdown' ? 'Shut down' : action;
    final description = seconds == 0
        ? 'Runs immediately after you confirm.'
        : 'Runs after $seconds seconds. You can cancel before it starts.';
    final accepted = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text('$label ${target.name}?'),
        content: Text(
          destructive
              ? '$description Unsaved work may block this action.'
              : description,
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const Text('Keep PC on'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: const Text('Confirm'),
          ),
        ],
      ),
    );
    if (accepted == true && identical(target, selected)) {
      await command('/power', 'POST', {
        'action': action,
        'delaySeconds': seconds,
        'confirmed': true,
      });
    }
  }

  Future<void> rememberVerifiedProfile(
    PcProfile updated,
    int generation, {
    Object? network,
  }) async {
    if (!mounted || generation != epoch || editingConnection) return;
    final original = profiles.where((p) => p.pin == updated.pin).firstOrNull;
    if (original == null || original.token != updated.token) return;
    final automatic = original
        .withAutomaticWakeHint(network)
        .automaticWakeOnLan;
    if ((original.keyPin == updated.keyPin &&
        original.address == updated.address &&
        original.localEndpoint == updated.localEndpoint &&
        listEquals(original.localCandidates, updated.localCandidates) &&
        original.tailscaleEndpoint == updated.tailscaleEndpoint &&
        original.bluetoothAddress == updated.bluetoothAddress &&
        original.connectionMode == updated.connectionMode &&
        original.automaticWakeOnLan == automatic &&
        !unsavedProfiles.contains(updated.pin))) {
      return;
    }
    updated = updated
        .withWakeOnLan(original.wakeOnLan)
        .withWakeRelay(original.wakeRelay)
        .withDesktopPassword(original.desktopPassword)
        .copy(automaticWakeOnLan: automatic);
    setState(() {
      profiles = profiles
          .map((p) => p.pin == updated.pin ? updated : p)
          .toList();
      if (selected?.pin == updated.pin) selected = updated;
    });
    unsavedProfiles.add(updated.pin);
    try {
      await store.save(profiles);
      unsavedProfiles.remove(updated.pin);
      if (mounted && selected?.pin == updated.pin) {
        unawaited(publishHomeShortcuts(selected));
      }
    } catch (_) {
      if (mounted && generation == epoch) {
        setState(
          () => message =
              'Connected, but the renewed identity could not be saved securely. Try connecting again.',
        );
      }
    }
  }

  Future<void> wakeSettings() async {
    final target = selected;
    if (target == null || busy || editingConnection) return;
    editingConnection = true;
    try {
      final edited = await showDialog<WakePcEdit>(
        context: context,
        builder: (_) => WakePcEditor(profile: target),
      );
      if (!mounted || edited == null || selected?.pin != target.pin) return;
      setState(() => busy = true);
      final updated = selected!
          .withWakeOnLan(edited.settings)
          .withWakeRelay(edited.binding);
      final saved = profiles
          .map((p) => p.pin == target.pin ? updated : p)
          .toList();
      await store.save(saved);
      if (!mounted) return;
      setState(() {
        profiles = saved;
        selected = updated;
        awaitingWake = false;
        feedback = edited.binding == null || edited.binding!.localOnly
            ? 'Wake route: direct local Wi-Fi.'
            : 'Wake route: saved wake device. Its configured connection will be checked before sending.';
        feedbackError = false;
      });
      unawaited(publishHomeShortcuts(updated));
    } catch (_) {
      if (mounted) {
        setState(() {
          feedback = 'Could not save Wake PC settings securely.';
          feedbackError = true;
        });
      }
    } finally {
      editingConnection = false;
      if (mounted) {
        setState(() => busy = false);
        unawaited(refresh());
      }
    }
  }

  Future<void> wakeSelected() async {
    final target = selected;
    if (target == null ||
        !target.canWake ||
        status != null ||
        busy ||
        editingConnection ||
        !foreground ||
        pairingRequired.contains(target.pin)) {
      return;
    }
    final generation = epoch;
    setState(() {
      busy = true;
      awaitingWake = false;
      feedback = target.wakeRelay == null || target.wakeRelay!.localOnly
          ? 'Sending wake packet…'
          : 'Contacting wake device…';
      feedbackError = false;
    });
    try {
      await wakePc(target);
      if (!mounted || generation != epoch) return;
      setState(() {
        awaitingWake = status == null;
        feedback = awaitingWake
            ? 'Wake packet sent. Waiting for PC…'
            : '${target.name} is online.';
        feedbackError = false;
      });
    } catch (error) {
      if (!mounted || generation != epoch) return;
      setState(() {
        feedback = error is WakeRelayException
            ? error.message
            : error is PlatformException
            ? error.message ?? 'Could not send the wake packet.'
            : 'Could not send the wake packet.';
        feedbackError = true;
      });
    } finally {
      if (mounted && generation == epoch) {
        setState(() => busy = false);
        unawaited(refresh());
      }
    }
  }

  Future<bool> connectionSettings() async {
    final target = selected;
    if (target == null || busy || editingConnection) return false;
    editingConnection = true;
    epoch++;
    try {
      final mode = await showDialog<String>(
        context: context,
        builder: (_) => ConnectionSettingsDialog(
          readProfile: () => selected ?? target,
          readTransport: () => status == null ? null : api?.transportLabel,
          onSaveAddress: saveNetworkAddress,
          onOpenBluetoothSettings: openPhoneBluetoothSettings,
        ),
      );
      final current = selected;
      if (!mounted ||
          mode == null ||
          current == null ||
          current.pin != target.pin ||
          busy) {
        return false;
      }
      final prepareBluetooth = mode == 'bluetooth';
      final address = current.bluetoothAddress;
      if (prepareBluetooth && address == null) {
        setState(() {
          feedback =
              'Connect to this PC over Wi-Fi before setting up Bluetooth.';
          feedbackError = true;
        });
        return true;
      }
      try {
        if (prepareBluetooth) {
          setState(() {
            busy = true;
            feedback =
                'Setting up Bluetooth. Confirm the pairing prompt on both devices if shown.';
            feedbackError = false;
          });
          if (!await PhoneBluetooth.requestAccess()) {
            throw const FormatException(
              'Allow Nearby devices to set up Bluetooth.',
            );
          }
          if (!mounted || selected?.pin != target.pin) return false;
          await PhoneBluetooth.pair(address!);
          if (!mounted || selected?.pin != target.pin) return false;
        }
        if (!mounted || selected?.pin != target.pin) return false;
        final updated = current.withConnectionMode(mode);
        final saved = profiles
            .map((p) => p.pin == target.pin ? updated : p)
            .toList();
        await store.save(saved);
        if (!mounted || selected?.pin != target.pin) return false;
        setState(() => profiles = saved);
        sessions.forget(updated.pin);
        select(updated);
      } catch (error) {
        if (mounted && selected?.pin == target.pin) {
          setState(() {
            feedback = friendly(error);
            feedbackError = true;
          });
        }
      } finally {
        if (mounted && prepareBluetooth) setState(() => busy = false);
      }
      return true;
    } finally {
      editingConnection = false;
      if (mounted) refresh(devices: true);
    }
  }

  Future<void> openPhoneBluetoothSettings() async {
    try {
      if (await PhoneBluetooth.requestAccess()) {
        await PhoneBluetooth.openSettings();
      }
    } catch (error) {
      if (mounted) {
        setState(() => message = friendly(error));
      }
    }
  }

  Future<String?> saveNetworkAddress(
    PcProfile target,
    String endpoint, {
    String? modeAfterSave,
  }) async {
    if (!mounted || selected?.pin != target.pin) {
      return 'Select this PC again before saving its address.';
    }
    final generation = epoch;
    VerifiedPcConnection? verified;
    setState(() => busy = true);
    try {
      // Verify exactly the edited route; no fallback can validate a different address.
      verified = await reconnectPc(target.atAddress(endpoint), [
        endpoint,
      ], createApi: widget.createApi);
      if (!mounted || generation != epoch) return 'The selected PC changed.';
      final updated = verified.profile
          .withNetworkHints(verified.status['networkConnection'])
          .withAutomaticWakeHint(verified.status['networkConnection'])
          .withConnectionMode(modeAfterSave ?? target.connectionMode);
      final saved = profiles
          .map((p) => p.pin == target.pin ? updated : p)
          .toList();
      await store.save(saved);
      if (!mounted || generation != epoch) return 'The selected PC changed.';
      setState(() => profiles = saved);
      sessions.forget(updated.pin);
      select(updated);
      return null;
    } catch (error) {
      return 'Address was not saved. ${friendly(error)}';
    } finally {
      verified?.api.close();
      if (mounted) setState(() => busy = false);
    }
  }

  Future<void> recoverPc() async {
    final target = selected;
    if (target == null || busy) return;
    await enrollPc(recovering: target);
  }

  Future<void> addPc() => enrollPc();

  Future<void> enrollPc({PcProfile? recovering}) async {
    if (editingConnection) return;
    editingConnection = true;
    epoch++;
    try {
      final result = await Navigator.push<PcProfile>(
        context,
        MaterialPageRoute(builder: (_) => PairPage(recovering: recovering)),
      );
      if (!mounted || result == null) return;
      final saved = replacePcProfile(profiles, result, recovering: recovering);
      try {
        await store.save(saved);
        if (!mounted) return;
        setState(() => profiles = saved);
        pairingRequired.remove(result.pin);
        if (recovering != null) pairingRequired.remove(recovering.pin);
        select(result);
        startDiscovery();
      } catch (_) {
        if (mounted) {
          setState(
            () => message =
                'Could not save pairing securely. Revoke the new entry on the PC and try again.',
          );
        }
      }
    } finally {
      editingConnection = false;
      if (mounted) refresh(devices: true);
    }
  }

  Future<void> forget() async {
    final target = selected;
    if (target == null || busy) return;
    final ok = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text('Forget ${target.name}?'),
        content: const Text(
          'This removes the phone’s saved connection. Revoke this phone on the PC to invalidate its credential.',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: const Text('Forget'),
          ),
        ],
      ),
    );
    if (ok != true || !mounted) return;
    final saved = profiles.where((p) => !identical(p, target)).toList();
    try {
      await store.save(saved);
      if (!mounted) return;
      epoch++;
      sessions.forget(target.pin);
      setState(() {
        profiles = saved;
        selected = null;
        status = null;
        message = 'Connection forgotten';
      });
      final preferred = await store.lastSelected();
      if (!mounted) return;
      if (saved.isNotEmpty) {
        select(
          saved.where((p) => normalizePin(p.pin) == preferred).firstOrNull ??
              saved.first,
        );
        startDiscovery();
        unawaited(probeSaved());
      } else {
        unawaited(publishHomeShortcuts(null));
      }
    } catch (_) {
      if (mounted) {
        setState(() => message = 'Could not update protected storage.');
      }
    }
  }

  void startDiscovery() {
    if (!foreground || discoverySubscription != null || profiles.isEmpty) {
      return;
    }
    discoverySubscription = PcDiscovery().events.listen(
      (event) {
        if (!mounted) return;
        ConnectionDiagnostics.record('Discovery', switch (event['kind']) {
          'found' => 'Resolved ${event['address']}',
          'lost' => 'Service unavailable',
          'started' => 'Looking for PCs',
          _ => 'Discovery unavailable',
        }, detail: true);
        if (event['kind'] == 'error') {
          setState(
            () => discoveryMessage =
                'Discovery is unavailable. Trying saved addresses; check local network permission and Wi-Fi.',
          );
          return;
        }
        if (event['kind'] == 'started') {
          setState(
            () => discoveryMessage =
                'Automatically looking for saved PCs nearby.',
          );
          return;
        }
        for (final profile in profiles) {
          final address = discoveredAddress(profile, event);
          if (address == null) continue;
          final key = normalizePin(profile.pin);
          candidates.record(key, address);
        }
        if (status == null) refresh(devices: true);
        unawaited(probeSaved());
      },
      onError: (Object _) {
        if (mounted) {
          setState(
            () => discoveryMessage =
                'Discovery unavailable. Saved addresses are still tried automatically.',
          );
        }
      },
    );
  }

  void stopDiscovery() {
    final previous = discoverySubscription;
    discoverySubscription = null;
    unawaited(previous?.cancel() ?? Future<void>.value());
  }

  Future<void> probeSaved() async {
    if (probing || busy || editingConnection || !foreground) return;
    probing = true;
    try {
      for (final profile in List<PcProfile>.of(profiles)) {
        if (!mounted || !foreground || editingConnection) break;
        if (normalizePin(profile.pin) == normalizePin(selected?.pin ?? '') ||
            pairingRequired.contains(profile.pin)) {
          continue;
        }
        final key = normalizePin(profile.pin);
        if (DateTime.now()
                .difference(verifiedAt[key] ?? DateTime(2000))
                .inSeconds <
            10) {
          continue;
        }
        final generation = epoch;
        try {
          final session = sessions.forProfile(profile);
          await session.probe(profile, candidates.addresses(key), (
            connection,
          ) async {
            if (mounted) {
              await rememberVerifiedProfile(
                connection.profile,
                generation,
                network: connection.status['networkConnection'],
              );
              if (mounted) setState(() => verifiedAt[key] = DateTime.now());
            }
          });
          // A small read-only snapshot lets Stats render this PC on selection.
          final client = session.api;
          if (client != null &&
              !client.isBluetooth &&
              !session.stats.fresh(const Duration(seconds: 10))) {
            try {
              await session.stats.fetch(client);
            } catch (error) {
              if (error is PcApiException && error.statusCode == 401) {
                session.disconnect();
                rethrow;
              }
              if (error is PcApiException && error.statusCode == 429) {
                session.rateLimited(error);
              }
            }
          }
          if (selected?.pin != profile.pin &&
              session.api?.isBluetooth == true) {
            session.disconnect();
          }
        } catch (error) {
          if (error is PcApiException && error.statusCode == 401 && mounted) {
            setState(() => pairingRequired.add(profile.pin));
          }
        }
      }
    } finally {
      probing = false;
    }
  }

  PcAvailability profileStatus(PcProfile profile) {
    if (pairingRequired.contains(profile.pin)) {
      return PcAvailability.pairingRequired;
    }
    if (profile.pin == selected?.pin) {
      return status != null ? PcAvailability.connected : PcAvailability.offline;
    }
    final seen = verifiedAt[normalizePin(profile.pin)];
    return seen != null && DateTime.now().difference(seen).inSeconds < 20
        ? PcAvailability.available
        : PcAvailability.offline;
  }

  Future<void> takeHomeDesktopRequest() async {
    if (!homeScreenReady || !mounted) return;
    String? id;
    try {
      id = await homeScreenChannel.invokeMethod<String>('takeDesktopRequest');
    } on MissingPluginException {
      return;
    } on PlatformException {
      return;
    }
    if (!mounted || id == null) return;
    final target = profiles.where((p) => homeProfileId(p) == id).firstOrNull;
    if (target == null) {
      showHomeDesktopError('This PC is no longer paired.');
      return;
    }
    if (desktopRevision != null ||
        busy ||
        editingConnection ||
        ModalRoute.of(context)?.isCurrent != true) {
      ScaffoldMessenger.of(context).showSnackBar(
        const SnackBar(
          content: Text('Finish the current TapMyPC action first.'),
        ),
      );
      return;
    }
    if (selected?.pin != target.pin) select(target);
    if (pairingRequired.contains(target.pin)) {
      showHomeDesktopError('Pair ${target.name} again to open Remote Desktop.');
      return;
    }
    homeDesktopPin = target.pin;
    unawaited(refresh());
  }

  void finishHomeDesktopRequest(int generation) {
    final target = selected;
    if (target == null || target.pin != homeDesktopPin || generation != epoch) {
      return;
    }
    homeDesktopPin = null;
    if (status == null) {
      showHomeDesktopError('Could not reach ${target.name}.');
    } else if (api?.isBluetooth == true) {
      showHomeDesktopError('Remote Desktop requires Wi-Fi or Tailscale.');
    } else if (status?['remoteDesktopEnabled'] != true) {
      showHomeDesktopError('Remote Desktop is unavailable for ${target.name}.');
    } else if (ModalRoute.of(context)?.isCurrent == true) {
      unawaited(openRemoteDesktop());
    }
  }

  void showHomeDesktopError(String text) {
    setState(() {
      feedback = text;
      feedbackError = true;
    });
  }

  Future<void> openRemoteDesktop() async {
    final client = api;
    final target = selected;
    if (client == null ||
        target == null ||
        client.isBluetooth ||
        desktopRevision != null ||
        status?['remoteDesktopEnabled'] != true) {
      return;
    }
    final value = status?['remoteDesktopRevision'];
    final revision = ValueNotifier<int?>(value is int ? value : null);
    final audio = status?['remoteDesktopAudioEnabled'];
    final audioPermission = ValueNotifier<bool?>(audio is bool ? audio : null);
    desktopRevision = revision;
    desktopAudioPermission = audioPermission;
    try {
      await Navigator.of(context).push<void>(
        MaterialPageRoute(
          builder: (_) => RemoteDesktopPage(
            profile: client.verifiedProfile.withDesktopPassword(
              target.desktopPassword,
            ),
            revision: revision,
            audioPermission: audioPermission,
            preferences: desktopPreferences,
            savePassword: (password) =>
                saveRemoteDesktopPassword(target, password),
          ),
        ),
      );
    } finally {
      desktopRevision = null;
      revision.dispose();
      desktopAudioPermission = null;
      audioPermission.dispose();
    }
  }

  Future<void> saveRemoteDesktopPassword(
    PcProfile target,
    String? password,
  ) async {
    PcProfile? getCurrent() => profiles
        .where(
          (profile) =>
              profile.pin == target.pin && profile.token == target.token,
        )
        .firstOrNull;

    void update(PcProfile current, String? value) {
      final updated = current.withDesktopPassword(value);
      setState(() {
        profiles = profiles
            .map((p) => identical(p, current) ? updated : p)
            .toList();
        if (selected?.pin == current.pin && selected?.token == current.token) {
          selected = updated;
        }
      });
    }

    final current = getCurrent();
    if (!mounted || current == null) throw StateError('Pair this PC again.');
    if (current.desktopPassword == password) return;
    update(current, password);
    try {
      await store.save(profiles);
    } catch (_) {
      final latest = getCurrent();
      if (mounted && latest != null && latest.desktopPassword == password) {
        update(latest, current.desktopPassword);
      }
      rethrow;
    }
  }

  @override
  Widget build(BuildContext context) => RemoteDashboard(
    profiles: profiles,
    selected: selected,
    status: status,
    message: message,
    appVersion: appVersion,
    discoveryMessage: discoveryMessage,
    busy: busy,
    feedback: feedback,
    feedbackError: feedbackError,
    pending: pendingSnapshot,
    serverTime: lastServerTime,
    deviceErrors: deviceErrors,
    outputs: outputs,
    monitors: monitors,
    shortcuts: shortcuts,
    profileStatus: profileStatus,
    onSelect: select,
    onAdd: addPc,
    onForget: forget,
    onRecover: recoverPc,
    onConnection: connectionSettings,
    onWakeSettings: wakeSettings,
    onWake: pairingRequired.contains(selected?.pin) ? null : wakeSelected,
    onRemoteDesktop: status?['remoteDesktopEnabled'] == true
        ? openRemoteDesktop
        : null,
    onRefresh: () => refresh(devices: true),
    onHelp: () => showDialog<void>(
      context: context,
      builder: (_) => const ConnectionHelpDialog(),
    ),
    send: command,
    power: power,
    onBluetooth: setBluetooth,
    usingBluetooth: api?.isBluetooth ?? false,
    monitoringApi: status == null ? null : api,
    monitoringCache: selected == null ? null : polling.stats,
    lastKnownStatus: selected == null ? null : polling.cachedStatus,
    connectionTransport: api?.transportLabel,
    onVolumePreview: (value) =>
        setState(() => status!['audio']['volume'] = value.round()),
    onBrightnessPreview: (id, value) => setState(
      () => monitors.firstWhere((m) => m['id'] == id)['brightness'] = value
          .round(),
    ),
  );

  @override
  void dispose() {
    epoch++;
    homeScreenChannel.setMethodCallHandler(null);
    stopDiscovery();
    pollTimer?.cancel();
    commandRefresh?.cancel();
    sessions.clear();
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }
}

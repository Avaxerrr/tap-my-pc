import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';
import 'connection_diagnostics.dart';
import 'certificate_identity.dart';
import 'phone_identity.dart';
import 'wake_on_lan.dart';
import 'wake_relay.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';

String normalizePin(String value) =>
    value.replaceAll(RegExp(r'[:\s-]'), '').toLowerCase();

/// Direct IP endpoints match the desktop listener's strict Host validation.
String networkAddress(String value) {
  final uri = Uri.tryParse(value.trim());
  if (uri == null ||
      uri.scheme != 'https' ||
      InternetAddress.tryParse(uri.host)?.type != InternetAddressType.IPv4 ||
      uri.userInfo.isNotEmpty ||
      (uri.path.isNotEmpty && uri.path != '/') ||
      uri.hasQuery ||
      uri.hasFragment ||
      uri.port < 1024 ||
      uri.port > 65535) {
    throw const FormatException(
      'Copy the full HTTPS IPv4 address and port shown on the PC, for example https://100.80.90.100:45831.',
    );
  }
  return uri.origin;
}

bool isTailscaleAddress(String address) {
  final ip = InternetAddress.tryParse(Uri.tryParse(address)?.host ?? '');
  final bytes = ip?.rawAddress;
  return bytes != null &&
      bytes.length == 4 &&
      bytes[0] == 100 &&
      bytes[1] >= 64 &&
      bytes[1] <= 127;
}

String connectionModeLabel(String mode) => switch (mode) {
  'local' || 'wifi' => 'Local network only',
  'tailscale' => 'Tailscale only',
  'bluetooth' => 'Bluetooth only',
  _ => 'Automatic',
};

List<String> localRecoveryCandidates(Object? value) {
  if (value is! List) return const [];
  final result = <String>{};
  for (final raw in value.take(12)) {
    if (raw is! String) continue;
    try {
      final endpoint = networkAddress(raw);
      final bytes = InternetAddress(endpointHost(endpoint)).rawAddress;
      if (bytes[0] == 10 ||
          (bytes[0] == 192 && bytes[1] == 168) ||
          (bytes[0] == 172 && bytes[1] >= 16 && bytes[1] <= 31)) {
        result.add(endpoint);
      }
    } on FormatException {
      // Optional recovery hints cannot relax endpoint validation.
    }
    if (result.length == 3) break;
  }
  return result.toList(growable: false);
}

/// Keep the active endpoint separate from the saved addresses for each route.
class PcProfile {
  final String name, address, pin, token;
  final String? keyPin, bluetoothAddress, localAddress, tailscaleAddress;
  final String? desktopPassword;
  final String connectionMode;
  final List<String> localCandidates;
  final WakeOnLanSettings? wakeOnLan, automaticWakeOnLan;
  final WakeRelayBinding? wakeRelay;
  bool get canWake => wakeRelay != null || effectiveWakeOnLan != null;
  WakeOnLanSettings? get effectiveWakeOnLan => wakeOnLan ?? automaticWakeOnLan;
  const PcProfile(
    this.name,
    this.address,
    this.pin,
    this.token, {
    this.keyPin,
    this.bluetoothAddress,
    this.localAddress,
    this.tailscaleAddress,
    this.connectionMode = 'auto',
    this.localCandidates = const [],
    this.wakeOnLan,
    this.automaticWakeOnLan,
    this.desktopPassword,
    this.wakeRelay,
  });
  String? get localEndpoint =>
      localAddress ?? (isTailscaleAddress(address) ? null : address);
  String? get tailscaleEndpoint =>
      tailscaleAddress ?? (isTailscaleAddress(address) ? address : null);

  PcProfile copy({
    String? address,
    String? token,
    String? keyPin,
    String? bluetoothAddress,
    String? localAddress,
    String? tailscaleAddress,
    String? connectionMode,
    List<String>? localCandidates,
    WakeOnLanSettings? wakeOnLan,
    bool clearWakeOnLan = false,
    WakeOnLanSettings? automaticWakeOnLan,
    String? desktopPassword,
    bool clearDesktopPassword = false,
    WakeRelayBinding? wakeRelay,
    bool clearWakeRelay = false,
  }) => PcProfile(
    name,
    address ?? this.address,
    pin,
    token ?? this.token,
    keyPin: keyPin ?? this.keyPin,
    bluetoothAddress: bluetoothAddress ?? this.bluetoothAddress,
    localAddress: localAddress ?? localEndpoint,
    tailscaleAddress: tailscaleAddress ?? tailscaleEndpoint,
    connectionMode: connectionMode ?? this.connectionMode,
    localCandidates: localCandidates ?? this.localCandidates,
    wakeOnLan: clearWakeOnLan ? null : wakeOnLan ?? this.wakeOnLan,
    automaticWakeOnLan: automaticWakeOnLan ?? this.automaticWakeOnLan,
    wakeRelay: clearWakeRelay ? null : wakeRelay ?? this.wakeRelay,
    desktopPassword: clearDesktopPassword
        ? null
        : desktopPassword ?? this.desktopPassword,
  );
  PcProfile atAddress(String next) => copy(
    address: next,
    localAddress: isTailscaleAddress(next) ? null : next,
    tailscaleAddress: isTailscaleAddress(next) ? next : null,
  );
  PcProfile withKeyPin(String key) => copy(keyPin: key);
  PcProfile withToken(String credential) => copy(token: credential);
  PcProfile withConnectionMode(String mode) => copy(connectionMode: mode);
  PcProfile withBluetoothAddress(String address) =>
      copy(bluetoothAddress: address);
  PcProfile withDesktopPassword(String? password) =>
      copy(desktopPassword: password, clearDesktopPassword: password == null);
  PcProfile withWakeOnLan(WakeOnLanSettings? settings) =>
      copy(wakeOnLan: settings, clearWakeOnLan: settings == null);
  PcProfile withWakeRelay(WakeRelayBinding? binding) =>
      copy(wakeRelay: binding, clearWakeRelay: binding == null);

  PcProfile withAutomaticWakeHint(Object? network) => network is Map
      ? copy(
          automaticWakeOnLan: WakeOnLanSettings.fromJson(network['wakeOnLan']),
        )
      : this;

  PcProfile withNetworkHints(dynamic value) {
    if (value is! Map) return this;
    var updated = value.containsKey('localCandidates')
        ? copy(
            localCandidates: localRecoveryCandidates(value['localCandidates']),
          )
        : this;
    for (final key in ['localAddress', 'tailscaleAddress']) {
      final raw = value[key];
      if (raw is! String) continue;
      try {
        final endpoint = networkAddress(raw);
        final ip = InternetAddress(endpointHost(endpoint));
        final bytes = ip.rawAddress;
        final local =
            ip.isLoopback ||
            bytes[0] == 10 ||
            (bytes[0] == 192 && bytes[1] == 168) ||
            (bytes[0] == 172 && bytes[1] >= 16 && bytes[1] <= 31);
        if (key == 'tailscaleAddress' && isTailscaleAddress(endpoint)) {
          updated = updated.copy(tailscaleAddress: endpoint);
        } else if (key == 'localAddress' && local) {
          updated = updated.copy(localAddress: endpoint);
        }
      } on FormatException {
        /* Invalid optional hints never invalidate control. */
      }
    }
    return updated;
  }

  Map<String, dynamic> toJson() => {
    'name': name,
    'address': address,
    'pin': pin,
    'token': token,
    if (desktopPassword != null) 'desktopPassword': desktopPassword,
    if (keyPin != null) 'keyPin': keyPin,
    if (bluetoothAddress != null) 'bluetoothAddress': bluetoothAddress,
    if (localEndpoint != null) 'localAddress': localEndpoint,
    if (localCandidates.isNotEmpty) 'localCandidates': localCandidates,
    if (tailscaleEndpoint != null) 'tailscaleAddress': tailscaleEndpoint,
    if (connectionMode != 'auto') 'connectionMode': connectionMode,
    if (wakeOnLan != null) 'wakeOnLan': wakeOnLan!.toJson(),
    if (wakeRelay != null) 'wakeRelay': wakeRelay!.toJson(),
    if (automaticWakeOnLan != null)
      'automaticWakeOnLan': automaticWakeOnLan!.toJson(),
  };
  factory PcProfile.fromJson(Map<String, dynamic> j) {
    var mode = j['connectionMode'] ?? 'auto';
    if (mode == 'wifi') {
      mode = isTailscaleAddress(j['address']) ? 'tailscale' : 'local';
    }
    return PcProfile(
      j['name'],
      j['address'],
      j['pin'],
      j['token'],
      keyPin: j['keyPin'],
      desktopPassword: switch (j['desktopPassword']) {
        final String password when password.isNotEmpty => password,
        _ => null,
      },
      bluetoothAddress: j['bluetoothAddress'],
      localAddress: j['localAddress'],
      localCandidates: localRecoveryCandidates(j['localCandidates']),
      tailscaleAddress: j['tailscaleAddress'],
      connectionMode: mode,
      wakeOnLan: WakeOnLanSettings.fromJson(j['wakeOnLan']),
      automaticWakeOnLan: WakeOnLanSettings.fromJson(j['automaticWakeOnLan']),
      wakeRelay: j['wakeRelay'] == null
          ? null
          : WakeRelayBinding.fromJson(j['wakeRelay']) ??
                const WakeRelayBinding('', ''),
    );
  }
}

/// Manual enrollment accepts an IPv4 address, IP:port, or a copied HTTPS link.
String pairingAddress(String input, {int defaultPort = 45831}) {
  final raw = input.trim();
  final uri = Uri.tryParse(raw.contains('://') ? raw : 'https://$raw');
  if (uri == null ||
      uri.host.isEmpty ||
      defaultPort < 1024 ||
      defaultPort > 65535) {
    throw const FormatException(
      'Enter the PC IPv4 address, for example 192.168.1.6. Add :port if the PC uses a custom port.',
    );
  }
  return networkAddress(
    (uri.hasPort ? uri : uri.replace(port: defaultPort)).toString(),
  );
}

String endpointHost(String address) => Uri.parse(address).host;

/// IP entry uses the PC's already known port; full links are accepted for convenience.
String configuredNetworkAddress(
  String input,
  PcProfile profile, {
  required bool tailscale,
  String? port,
}) {
  final raw = input.trim();
  final saved = tailscale ? profile.tailscaleEndpoint : profile.localEndpoint;
  final number = port == null
      ? Uri.parse(saved ?? profile.address).port
      : int.tryParse(port);
  if (number == null || number < 1024 || number > 65535) {
    throw const FormatException(
      'Use the same TapMyPC port as the PC (1024–65535).',
    );
  }
  final endpoint = networkAddress(
    raw.contains('://') ? raw : 'https://$raw:$number',
  );
  if (isTailscaleAddress(endpoint) != tailscale) {
    throw FormatException(
      tailscale
          ? 'Enter the PC Tailscale IPv4 address (100.64–100.127.x.x).'
          : 'Use the local network address here; Tailscale has a separate address.',
    );
  }
  return endpoint;
}

/// Re-enrollment replaces only the deliberately selected profile and duplicate trusted identity.
List<PcProfile> replacePcProfile(
  List<PcProfile> profiles,
  PcProfile result, {
  PcProfile? recovering,
}) => [
  ...profiles.where(
    (p) =>
        p.pin != recovering?.pin &&
        p.pin != result.pin &&
        !(result.keyPin != null && p.keyPin == result.keyPin),
  ),
  result,
];

class ProfileStore {
  static Future<void> _writes = Future<void>.value();
  final FlutterSecureStorage storage;
  const ProfileStore([this.storage = const FlutterSecureStorage()]);
  Future<String?> lastSelected() => storage.read(key: 'tapmypc.selected.v1');
  Future<void> select(String pin) =>
      storage.write(key: 'tapmypc.selected.v1', value: normalizePin(pin));
  Future<List<PcProfile>> load() async {
    final value = await storage.read(key: 'tapmypc.profiles.v1');
    if (value == null) return [];
    return (jsonDecode(value) as List)
        .map((j) => PcProfile.fromJson(Map<String, dynamic>.from(j)))
        .toList();
  }

  Future<void> save(List<PcProfile> profiles) {
    final value = jsonEncode(profiles.map((p) => p.toJson()).toList());
    return _writes = _writes
        .catchError((Object _) {})
        .then((_) => storage.write(key: 'tapmypc.profiles.v1', value: value));
  }
}

String connectionFailure(Object error) => switch (error) {
  SocketException e
      when e.osError?.errorCode == 113 || e.osError?.errorCode == 10065 =>
    'No route to the PC. Router or guest Wi-Fi settings may block communication between devices. Also check the PC address, selected adapter and VPN routing.',
  SocketException e
      when e.osError?.errorCode == 111 || e.osError?.errorCode == 10061 =>
    'Connection refused. Check that PC connections are started at this address and port.',
  SocketException() || TimeoutException() =>
    'Could not reach the PC. Check its address, listener, firewall and VPN. Router or guest Wi-Fi isolation may block device-to-device access. A timeout alone cannot identify the cause.',
  HandshakeException() =>
    'PC certificate verification or TLS connection failed. Check the PC identity and device clocks.',
  _ => error.toString(),
};

class PcApi {
  final PcProfile profile;
  late final HttpClient _client;
  late final String _requestAddress;
  Duration _timeout = const Duration(seconds: 8);
  bool _bluetoothTunnel = false;
  String get transportLabel =>
      isTailscaleAddress(profile.address) ? 'Tailscale' : 'Local network';
  bool get isBluetooth => false;
  String? _verifiedKeyPin;
  PcProfile get verifiedProfile =>
      _verifiedKeyPin == null ? profile : profile.withKeyPin(_verifiedKeyPin!);
  PcApi(this.profile) {
    _initialize(profile.address);
  }
  PcApi.tunnel(
    this.profile,
    int port, {
    Duration requestTimeout = const Duration(seconds: 25),
  }) {
    if (port < 1 || port > 65535) {
      throw const FormatException('Invalid Bluetooth tunnel port.');
    }
    _timeout = requestTimeout;
    _bluetoothTunnel = true;
    _initialize('https://127.0.0.1:$port', tunnel: true);
    // A peer/channel carries one RFCOMM stream; queue optional HTTP requests on it.
    _client.maxConnectionsPerHost = 1;
  }
  void _initialize(String address, {bool tunnel = false}) {
    _requestAddress = address;
    final base = Uri.parse(address);
    if (base.scheme != 'https' ||
        base.host.isEmpty ||
        base.userInfo.isNotEmpty ||
        (base.path.isNotEmpty && base.path != '/') ||
        base.hasQuery ||
        base.hasFragment) {
      throw const FormatException(
        'Use an HTTPS PC address, with no path or credentials.',
      );
    }
    if (!RegExp(r'^[a-f0-9]{64}$').hasMatch(normalizePin(profile.pin))) {
      throw const FormatException(
        'Copy the SHA-256 certificate fingerprint from Advanced settings on the PC.',
      );
    }
    if (profile.keyPin != null &&
        !RegExp(r'^[a-f0-9]{64}$').hasMatch(profile.keyPin!)) {
      throw const FormatException(
        'The saved PC identity key is invalid. Pair again.',
      );
    }
    final connectTimeout = tunnel || isTailscaleAddress(address)
        ? _timeout
        : const Duration(seconds: 3);
    _client = HttpClient(context: SecurityContext(withTrustedRoots: false))
      ..connectionTimeout = connectTimeout;
    // Verify enrolled leaf or previously verified identity key before HTTP sees the socket.
    // No pairing code, bearer credential, or HTTP request is sent beforehand.
    _client.connectionFactory = (uri, proxyHost, proxyPort) async {
      if (uri.host != base.host || uri.port != base.port) {
        throw const HandshakeException('Unexpected PC endpoint.');
      }
      final pending =
          SecureSocket.connect(
            uri.host,
            uri.port,
            context: SecurityContext(withTrustedRoots: false),
            onBadCertificate: (cert) => acceptsCertificate(
              cert,
              normalizePin(profile.pin),
              profile.keyPin,
            ),
            timeout: connectTimeout,
          ).then<Socket>((socket) {
            final cert = socket.peerCertificate;
            if (cert == null ||
                !acceptsCertificate(
                  cert,
                  normalizePin(profile.pin),
                  profile.keyPin,
                )) {
              socket.destroy();
              throw const HandshakeException(
                'PC identity changed or its certificate is invalid. Check the PC clock; after a local identity reset, use Re-pair selected PC and scan its new QR.',
              );
            }
            _verifiedKeyPin = certificateKeyPin(cert.der);
            return socket;
          });
      return ConnectionTask.fromSocket(pending, () {
        pending.then((s) => s.destroy(), onError: (Object _) {});
      });
    };
  }

  Future<dynamic> request(
    String path, {
    String method = 'GET',
    Object? body,
  }) async {
    final pairing = path == '/pair' || path == '/pair/qr';
    if (!pairing && path != '/status') return _send(path, method, body);
    final base = Uri.parse(_requestAddress);
    final ip = InternetAddress.tryParse(base.host);
    final host = ip?.address ?? 'Network host';
    final port = base.port;
    final operation = pairing ? 'Pairing' : 'Status';
    final target = _bluetoothTunnel
        ? 'Bluetooth $operation'
        : '$host:$port $operation';
    final random = Random.secure();
    final requestId = List.generate(
      16,
      (_) => random.nextInt(256).toRadixString(16).padLeft(2, '0'),
    ).join();
    final timer = Stopwatch()..start();
    ConnectionDiagnostics.record(
      target,
      'Connecting request=$requestId',
      detail: !pairing,
    );
    try {
      final result = await _send(path, method, body, requestId: requestId);
      ConnectionDiagnostics.record(
        target,
        'Succeeded request=$requestId elapsedMs=${timer.elapsedMilliseconds}',
        detail: !pairing,
      );
      if (!pairing) ConnectionDiagnostics.record(target, 'Reachable');
      return result;
    } catch (error) {
      final reason = switch (error) {
        PcApiException e => 'HTTP ${e.statusCode}',
        HandshakeException() => 'TLS identity or handshake failed',
        HttpException() => 'HTTP connection interrupted',
        TimeoutException() => 'Timed out',
        SocketException e =>
          '${connectionFailure(e)} (OS ${e.osError?.errorCode ?? "unknown"})',
        _ => 'Connection failed',
      };
      ConnectionDiagnostics.record(
        target,
        '$reason request=$requestId elapsedMs=${timer.elapsedMilliseconds}',
      );
      rethrow;
    }
  }

  Future<dynamic> _send(
    String path,
    String method,
    Object? body, {
    String? requestId,
  }) async {
    final uri = Uri.parse(_requestAddress).resolve('/api/v1$path');
    HttpClientRequest? owned;
    StreamIterator<String>? bodyReader;
    var finished = false;
    var phase = 'connection or queue';
    final expired = TimeoutException('PC request deadline exceeded.', _timeout);
    Future<dynamic> exchange() async {
      final req = await _client.openUrl(method, uri);
      if (finished) {
        req.abort(expired);
        throw expired;
      }
      owned = req;
      phase = 'request preparation';
      req.followRedirects = false;
      if (requestId != null) req.headers.set('X-TapMyPC-Request-Id', requestId);
      if (profile.token.isNotEmpty) {
        req.headers.set('Authorization', 'Bearer ${profile.token}');
        final name = await PhoneIdentity.name();
        if (name != null) {
          req.headers.set(
            'X-TapMyPC-Device-Name',
            base64Encode(utf8.encode(name)),
          );
        }
      }
      if (body != null) {
        req.headers.contentType = ContentType.json;
        req.write(jsonEncode(body));
      }
      if (finished) throw expired;
      phase = 'response headers';
      final response = await req.close();
      phase = 'response body';
      final reader = bodyReader = StreamIterator(utf8.decoder.bind(response));
      final textBuffer = StringBuffer();
      while (await reader.moveNext()) {
        textBuffer.write(reader.current);
      }
      if (finished) throw expired;
      final text = textBuffer.toString();
      dynamic result;
      try {
        result = jsonDecode(text);
      } catch (_) {
        result = <String, dynamic>{};
      }
      if (response.statusCode < 200 || response.statusCode >= 300) {
        throw PcApiException(
          response.statusCode,
          result is Map
              ? result['error'] ?? 'Request failed (${response.statusCode}).'
              : 'Request failed.',
          retryAfter: response.statusCode == 429
              ? Duration(
                  seconds:
                      int.tryParse(
                        response.headers.value('retry-after') ?? '',
                      ) ??
                      60,
                )
              : null,
        );
      }
      return result;
    }

    try {
      return await exchange().timeout(
        _timeout,
        onTimeout: () {
          finished = true;
          ConnectionDiagnostics.record(
            _bluetoothTunnel ? 'Bluetooth request' : 'Network request',
            'Deadline expired during $phase${requestId == null ? '' : ' request=$requestId'}',
          );
          throw expired;
        },
      );
    } catch (error) {
      finished = true;
      // A fully consumed HTTP error retains its healthy connection (including 429).
      if (error is! PcApiException) {
        owned?.abort(error);
        // abort() has no effect once response headers have arrived. Cancel the
        // body subscription as well, so the one-stream tunnel is released.
        await bodyReader?.cancel();
      }
      rethrow;
    } finally {
      finished = true;
    }
  }

  static const remoteDesktopViewerStatusProtocol = 'tapmypc.viewer-status.v1';

  static const _remoteDesktopAudioProtocol = 'tapmypc.audio.opus.v1';

  Future<WebSocket> openRemoteDesktop() => _openRemoteDesktop(
    '/api/v1/remote-desktop',
    remoteDesktopViewerStatusProtocol,
  );

  Future<WebSocket> openRemoteDesktopAudio() async {
    final socket = await _openRemoteDesktop(
      '/api/v1/remote-desktop/audio',
      _remoteDesktopAudioProtocol,
    );
    if (socket.protocol != _remoteDesktopAudioProtocol) {
      unawaited(socket.close());
      throw const FormatException(
        'The PC did not negotiate Remote Desktop audio.',
      );
    }
    return socket;
  }

  Future<WebSocket> _openRemoteDesktop(String path, String protocol) async {
    if (isBluetooth || profile.token.isEmpty) {
      throw StateError('Connect to a paired PC over Wi-Fi or Tailscale.');
    }
    final uri = Uri.parse(_requestAddress).resolve(path).replace(scheme: 'wss');
    final connection = WebSocket.connect(
      uri.toString(),
      customClient: _client,
      compression: CompressionOptions.compressionOff,
      protocols: [protocol],
      headers: {'Authorization': 'Bearer ${profile.token}'},
    );
    final socket = await connection.timeout(
      _timeout,
      onTimeout: () {
        close();
        unawaited(
          connection.then<void>(closeRemoteDesktop, onError: (Object _) {}),
        );
        throw TimeoutException('Remote Desktop did not connect.');
      },
    );
    // A pause while a large screen update crosses the Android bridge also
    // pauses processing of pong frames. Allow extra time for that queue.
    return socket
      ..pingInterval = path.endsWith('/audio')
          ? const Duration(seconds: 20)
          : const Duration(seconds: 45);
  }

  Future<void> closeRemoteDesktop(WebSocket? socket) async {
    try {
      if (socket != null) {
        await socket
            .close(WebSocketStatus.normalClosure)
            .timeout(const Duration(seconds: 2));
      }
    } on Object {
      // A failed transport can also fail its close frame.
    } finally {
      close();
    }
  }

  void close() => _client.close(force: true);
}

class PcApiException extends HttpException {
  final int statusCode;
  final Duration? retryAfter;
  PcApiException(this.statusCode, super.message, {this.retryAfter});
}

String? discoveredAddress(PcProfile profile, Map<dynamic, dynamic> event) {
  if (event['kind'] != 'found' ||
      event['fingerprint'] is! String ||
      !(normalizePin(event['fingerprint']) == normalizePin(profile.pin) ||
          (profile.keyPin != null &&
              event['keyFingerprint'] == profile.keyPin)) ||
      event['address'] is! String) {
    return null;
  }
  final uri = Uri.tryParse(event['address']);
  if (uri == null ||
      uri.scheme != 'https' ||
      uri.userInfo.isNotEmpty ||
      uri.hasQuery ||
      uri.hasFragment ||
      (uri.path.isNotEmpty && uri.path != '/') ||
      uri.port < 1024 ||
      uri.port > 65535) {
    return null;
  }
  final ip = InternetAddress.tryParse(uri.host);
  if (ip == null || ip.type != InternetAddressType.IPv4) return null;
  final bytes = ip.rawAddress;
  final local =
      ip.isLoopback ||
      bytes[0] == 10 ||
      (bytes[0] == 192 && bytes[1] == 168) ||
      (bytes[0] == 172 && bytes[1] >= 16 && bytes[1] <= 31);
  return local ? uri.origin : null;
}

class VerifiedPcConnection {
  final PcProfile profile;
  final PcApi api;
  final Map<String, dynamic> status;
  VerifiedPcConnection(this.profile, this.api, this.status);
}

/// Untrusted discovery only provides candidates. TLS identity verification in
/// PcApi runs before the saved bearer credential is sent to any candidate.
Future<VerifiedPcConnection> reconnectPc(
  PcProfile profile,
  Iterable<String> addresses, {
  PcApi Function(PcProfile) createApi = PcApi.new,
}) async {
  Object lastError = const SocketException('No reachable address found.');
  for (final address in addresses.toSet().take(5)) {
    PcApi? client;
    try {
      final candidate = profile.atAddress(address);
      client = createApi(candidate);
      final response = Map<String, dynamic>.from(
        await client
            .request('/status')
            .timeout(Duration(seconds: isTailscaleAddress(address) ? 8 : 4)),
      );
      return VerifiedPcConnection(
        client.verifiedProfile.withNetworkHints(response['networkConnection']),
        client,
        response,
      );
    } catch (error) {
      client?.close();
      if (error is PcApiException &&
          (error.statusCode == 401 || error.statusCode == 429)) {
        rethrow;
      }
      lastError = error;
    }
  }
  throw lastError;
}

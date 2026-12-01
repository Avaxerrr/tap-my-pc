import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'package:crypto/crypto.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';

import 'wake_on_lan.dart';

String secureRelayEndpoint(String value) {
  final raw = value.trim();
  final uri = Uri.tryParse(raw.contains('://') ? raw : 'https://$raw');
  final ip = InternetAddress.tryParse(uri?.host ?? '');
  if (uri == null ||
      uri.scheme != 'https' ||
      ip?.type != InternetAddressType.IPv4 ||
      ip!.isLoopback ||
      ip.isMulticast ||
      ip.rawAddress.first == 0 ||
      ip.rawAddress.first >= 224 ||
      ip.address == '255.255.255.255' ||
      uri.userInfo.isNotEmpty ||
      uri.hasQuery ||
      uri.hasFragment ||
      (uri.path.isNotEmpty && uri.path != '/') ||
      uri.port < 1 ||
      uri.port > 65535) {
    throw const FormatException(
      'Enter an HTTPS IPv4 relay address, including its port if needed.',
    );
  }
  return uri.origin;
}

String relayEndpoint(String value) {
  final raw = value.trim();
  final uri = Uri.tryParse(raw.contains('://') ? raw : 'http://$raw');
  final ip = InternetAddress.tryParse(uri?.host ?? '');
  final bytes = ip?.rawAddress;
  if (uri == null ||
      uri.scheme != 'http' ||
      bytes?.length != 4 ||
      bytes![0] != 100 ||
      bytes[1] < 64 ||
      bytes[1] > 127 ||
      uri.userInfo.isNotEmpty ||
      uri.hasQuery ||
      uri.hasFragment ||
      (uri.path.isNotEmpty && uri.path != '/') ||
      uri.port < 1 ||
      uri.port > 65535) {
    throw const FormatException(
      'Enter the relay’s Tailscale IPv4 address, optionally with :port. This adapter requires HTTP over an active Tailscale VPN.',
    );
  }
  return uri.origin;
}

String relayMac(String value) =>
    WakeOnLanSettings.parse(value, '255.255.255.255', '9').mac;

class WakeRelayBinding {
  final String relayId, mac;
  final bool localOnly;
  const WakeRelayBinding(this.relayId, this.mac, {this.localOnly = false});
  Map<String, Object> toJson() => {
    'relayId': relayId,
    'mac': mac,
    'localOnly': localOnly,
  };
  static WakeRelayBinding? fromJson(Object? value) {
    if (value is! Map ||
        value['relayId'] is! String ||
        (value['relayId'] as String).isEmpty ||
        (value['localOnly'] != null && value['localOnly'] is! bool) ||
        value['mac'] is! String) {
      return null;
    }
    try {
      return WakeRelayBinding(
        value['relayId'],
        relayMac(value['mac']),
        localOnly: value['localOnly'] == true,
      );
    } on FormatException {
      return null;
    }
  }
}

class WakeRelayConfig {
  final String id, name, endpoint, password;
  static const protocol = 'recoverygateway-v3';
  static const secureProtocol = 'wake-relay-v1-draft.1';
  final String kind, localEndpoint, token, spki, relayIdentity;
  bool get isSecure => kind == secureProtocol;
  const WakeRelayConfig({
    required this.id,
    required this.name,
    required this.endpoint,
    this.password = '',
    this.kind = protocol,
    this.localEndpoint = '',
    this.token = '',
    this.spki = '',
    this.relayIdentity = '',
  });
  static String newId() => List.generate(
    16,
    (_) => Random.secure().nextInt(256),
  ).map((v) => v.toRadixString(16).padLeft(2, '0')).join();
  Map<String, String> toJson() => {
    'id': id,
    'name': name,
    'endpoint': endpoint,
    if (!isSecure) 'password': password,
    'protocol': kind,
    if (isSecure) ...{
      'localEndpoint': localEndpoint,
      'token': token,
      'spki': spki,
      'relayIdentity': relayIdentity,
    },
  };
  factory WakeRelayConfig.fromJson(Map<String, dynamic> value) {
    if (value['protocol'] == secureProtocol) {
      final id = value['id'],
          name = value['name'],
          token = value['token'],
          spki = value['spki'],
          identity = value['relayIdentity'];
      if (id is! String ||
          id.isEmpty ||
          name is! String ||
          name.trim().isEmpty ||
          name.length > 64 ||
          token is! String ||
          !RegExp(r'^[A-Za-z0-9._~-]{32,128}$').hasMatch(token) ||
          spki is! String ||
          !RegExp(r'^[0-9a-f]{64}$').hasMatch(spki) ||
          identity is! String ||
          identity.isEmpty ||
          identity.length > 128 ||
          value['endpoint'] is! String ||
          value['localEndpoint'] is! String) {
        throw const FormatException(
          'Invalid secure relay credential or settings.',
        );
      }
      final local = value['localEndpoint'] as String,
          remote = value['endpoint'] as String;
      if (local.isEmpty && remote.isEmpty) {
        throw const FormatException('Enter at least one relay address.');
      }
      return WakeRelayConfig(
        id: id,
        name: name,
        kind: secureProtocol,
        endpoint: remote.isEmpty ? '' : secureRelayEndpoint(remote),
        localEndpoint: local.isEmpty ? '' : secureRelayEndpoint(local),
        token: token,
        spki: spki,
        relayIdentity: identity,
      );
    }
    if (value['protocol'] != protocol ||
        value['id'] is! String ||
        value['name'] is! String ||
        value['password'] is! String ||
        (value['id'] as String).isEmpty ||
        (value['password'] as String).isEmpty) {
      throw const FormatException('Unsupported saved relay configuration.');
    }
    return WakeRelayConfig(
      id: value['id'],
      name: value['name'],
      endpoint: relayEndpoint(value['endpoint']),
      password: value['password'],
    );
  }
}

class WakeRelayStore {
  final FlutterSecureStorage storage;
  const WakeRelayStore([this.storage = const FlutterSecureStorage()]);
  static const key = 'tapmypc.wake-relays.v1';
  static Future<void>? _writes;
  Future<void> _serialize(Future<void> Function() action) {
    final current = (_writes ?? Future<void>.value())
        .catchError((Object _) {})
        .then((_) => action());
    _writes = current;
    return current.whenComplete(() {
      if (identical(_writes, current)) _writes = null;
    });
  }

  Future<List<WakeRelayConfig>> load() async {
    final raw = await storage.read(key: key);
    if (raw == null) return [];
    return (jsonDecode(raw) as List)
        .map((v) => WakeRelayConfig.fromJson(Map<String, dynamic>.from(v)))
        .toList();
  }

  Future<void> put(WakeRelayConfig relay) => _serialize(() async {
    WakeRelayConfig.fromJson(relay.toJson());
    final all = await load();
    await storage.write(
      key: key,
      value: jsonEncode([
        ...all.where((r) => r.id != relay.id).map((r) => r.toJson()),
        relay.toJson(),
      ]),
    );
  });

  Future<void> remove(String id) => _serialize(() async {
    final all = await load();
    await storage.write(
      key: key,
      value: jsonEncode(
        all.where((r) => r.id != id).map((r) => r.toJson()).toList(),
      ),
    );
  });
}

class WakeRelayException implements Exception {
  final String message;
  const WakeRelayException(this.message);
  @override
  String toString() => message;
}

class RelayReply {
  final int status;
  final String body;
  final String? cookie;
  const RelayReply(this.status, this.body, [this.cookie]);
}

typedef RelayRequest =
    Future<RelayReply> Function(
      String endpoint,
      String path,
      Map<String, Object?>? body,
      String? cookie,
    );

Future<RelayReply> _nativeRequest(
  String endpoint,
  String path,
  Map<String, Object?>? body,
  String? cookie,
) async {
  try {
    final reply = await const MethodChannel('dev.tapmypc/wake_relay')
        .invokeMapMethod<String, dynamic>('request', {
          'endpoint': relayEndpoint(endpoint),
          'path': path,
          if (body != null) 'body': jsonEncode(body),
          'cookie': ?cookie,
        });
    if (reply == null) {
      throw const WakeRelayException('No reply from the relay.');
    }
    return RelayReply(
      reply['status'] as int,
      reply['body'] as String,
      reply['cookie'] as String?,
    );
  } on PlatformException catch (e) {
    throw WakeRelayException(e.message ?? 'Could not contact the relay.');
  }
}

// Runs off the UI thread. Bounds are checked before starting this work.
String relayProof(Map<String, Object?> input) {
  Uint8List hex(String s) => Uint8List.fromList([
    for (var i = 0; i < s.length; i += 2)
      int.parse(s.substring(i, i + 2), radix: 16),
  ]);
  final password = utf8.encode(input['password'] as String);
  final salt = hex(input['salt'] as String);
  final iterations = input['iterations'] as int;
  final hmac = Hmac(sha256, password);
  var u = hmac.convert([...salt, 0, 0, 0, 1]).bytes;
  final key = Uint8List.fromList(u);
  for (var n = 1; n < iterations; n++) {
    u = hmac.convert(u).bytes;
    for (var i = 0; i < key.length; i++) {
      key[i] ^= u[i];
    }
  }
  return Hmac(sha256, key).convert([
    ...utf8.encode(input['context'] as String),
    ...hex(input['nonce'] as String),
  ]).toString();
}

class RelayTarget {
  final String name, mac;
  const RelayTarget(this.name, this.mac);
}

/// RecoveryGateway-compatible API adapter. No PC credentials or route retries.
class RecoveryGatewayRelay {
  final RelayRequest request;
  const RecoveryGatewayRelay({this.request = _nativeRequest});

  Future<T> _session<T>(
    WakeRelayConfig config,
    Future<T> Function(
      Future<Map<String, dynamic>> Function(String, [Map<String, Object?>?]),
    )
    action,
  ) async {
    final endpoint = relayEndpoint(config.endpoint);
    String? cookie;
    Future<Map<String, dynamic>> call(
      String path, [
      Map<String, Object?>? body,
    ]) async {
      final reply = await request(endpoint, path, body, cookie);
      if (reply.status == 401 || reply.status == 403) {
        throw const WakeRelayException(
          'Relay authorization rejected. Check its password and access settings.',
        );
      }
      if (reply.status == 429) {
        throw const WakeRelayException(
          'Relay login is rate limited. Wait before trying again.',
        );
      }
      if (reply.status == 404) {
        throw const WakeRelayException(
          'Relay target or API was not found. Check the saved target.',
        );
      }
      if (reply.status != 200 || reply.body.length > 16384) {
        throw const WakeRelayException(
          'Relay rejected the request or returned an unsupported response.',
        );
      }
      if (reply.cookie != null) {
        if (!RegExp(
          r'^ts_session=[A-Za-z0-9_-]{16,128}$',
        ).hasMatch(reply.cookie!)) {
          throw const WakeRelayException('Relay returned an invalid session.');
        }
        cookie = reply.cookie;
      }
      try {
        final decoded = jsonDecode(reply.body);
        if (decoded is! Map<String, dynamic>) throw const FormatException();
        return decoded;
      } on FormatException {
        throw const WakeRelayException('Relay returned an invalid response.');
      }
    }

    try {
      final challenge = await call('/api/auth/challenge');
      bool hexField(String key, int max) =>
          challenge[key] is String &&
          RegExp('^[0-9a-fA-F]{$max}\$').hasMatch(challenge[key]);
      final iterations = challenge['iterations'];
      if (challenge['supported'] != true ||
          challenge['algorithm'] != 'PBKDF2-HMAC-SHA256' ||
          iterations is! int ||
          iterations < 1 ||
          iterations > 200000 ||
          !hexField('salt', 32) ||
          !hexField('nonce', 32) ||
          challenge['context'] is! String ||
          (challenge['context'] as String).length > 128) {
        throw const WakeRelayException(
          'Unsupported relay authentication challenge.',
        );
      }
      final proof = await compute(relayProof, {
        'password': config.password,
        'salt': challenge['salt'],
        'nonce': challenge['nonce'],
        'iterations': iterations,
        'context': challenge['context'],
      });
      final login = await call('/api/auth/login', {
        'nonce': challenge['nonce'],
        'proof': proof,
      });
      if (login['ok'] != true || cookie == null) {
        throw const WakeRelayException('Relay sign-in failed.');
      }
      return await action(call);
    } on WakeRelayException {
      rethrow;
    } catch (_) {
      throw const WakeRelayException(
        'Could not reach the relay. Check Tailscale and the relay address.',
      );
    } finally {
      if (cookie != null) {
        try {
          await call('/api/auth/logout', {});
        } catch (_) {
          /* Never mask send results or replay a request. */
        }
      }
    }
  }

  Future<List<RelayTarget>> targets(WakeRelayConfig config) =>
      _session(config, (call) async {
        final data = await call('/api/wol');
        final list = data['devices'];
        if (list is! List || list.length > 12) {
          throw const WakeRelayException('Unsupported relay address book.');
        }
        try {
          final targets = list.map((v) {
            if (v is! Map ||
                v['name'] is! String ||
                (v['name'] as String).length > 128) {
              throw const FormatException();
            }
            return RelayTarget(v['name'], relayMac(v['mac'] as String));
          }).toList();
          if (targets.map((t) => t.mac).toSet().length != targets.length) {
            throw const FormatException();
          }
          return targets;
        } catch (_) {
          throw const WakeRelayException(
            'Relay returned an invalid target list.',
          );
        }
      });

  Future<void> send(WakeRelayConfig config, String mac) async {
    final target = relayMac(mac);
    await _session(config, (call) async {
      Map<String, dynamic> result;
      try {
        result = await call('/api/wol/send', {'mac': target});
      } on WakeRelayException {
        rethrow;
      } catch (_) {
        throw const WakeRelayException(
          'Wake delivery is unknown. The request was not retried. Check the PC before sending again.',
        );
      }
      if (result['ok'] != true ||
          result['magic_packet_sent'] != true ||
          result['device_state'] != 'not_verified') {
        throw const WakeRelayException(
          'Relay did not confirm packet submission. The request was not retried.',
        );
      }
    });
  }
}

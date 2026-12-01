import 'dart:convert';
import 'package:flutter/services.dart';
import 'wake_relay.dart';

/// Only preflight reachability/identity failures may select another endpoint.
class RelayCandidateException extends WakeRelayException {
  const RelayCandidateException(super.message);
}

typedef SecureRelayRequest =
    Future<RelayReply> Function(
      WakeRelayConfig config,
      String endpoint,
      bool local,
      Map<String, Object?>? body,
    );

Future<RelayReply> _request(
  WakeRelayConfig config,
  String endpoint,
  bool local,
  Map<String, Object?>? body,
) async {
  try {
    final reply = await const MethodChannel('dev.tapmypc/wake_relay')
        .invokeMapMethod<String, dynamic>('secureRequest', {
          'endpoint': secureRelayEndpoint(endpoint),
          'local': local,
          'pin': config.spki,
          'token': config.token,
          if (body != null) 'body': jsonEncode(body),
        });
    if (reply == null) {
      throw const WakeRelayException('No reply from the relay.');
    }
    return RelayReply(reply['status'] as int, reply['body'] as String);
  } on PlatformException catch (e) {
    if (body == null &&
        (e.code == 'relay_candidate' || e.code == 'relay_identity')) {
      throw RelayCandidateException(e.message ?? 'Relay address unavailable.');
    }
    throw WakeRelayException(
      e.message ?? 'Relay request failed; it was not retried.',
    );
  }
}

class SecureRelaySelection {
  final String endpoint;
  final bool local;
  const SecureRelaySelection(this.endpoint, this.local);
}

/// Hardware-independent draft adapter. Target listing is not required.
class SecureWakeRelay {
  final SecureRelayRequest request;
  const SecureWakeRelay({this.request = _request});

  Map<String, dynamic> _decode(RelayReply reply) {
    if (reply.status != 200) {
      throw WakeRelayException(switch (reply.status) {
        401 || 403 =>
          'Relay rejected the wake credential. Check its permission or revocation.',
        404 =>
          'Relay target or API is unavailable. Check its allowed MAC addresses.',
        429 => 'Relay is rate limited. Wait before trying again.',
        _ =>
          'Relay rejected the request (HTTP ${reply.status}). It was not retried.',
      });
    }
    try {
      if (utf8.encode(reply.body).length > 16384) throw const FormatException();
      final value = jsonDecode(reply.body);
      if (value is! Map<String, dynamic>) throw const FormatException();
      return value;
    } catch (_) {
      throw const WakeRelayException(
        'Invalid relay response. The request was not retried.',
      );
    }
  }

  Future<SecureRelaySelection> check(WakeRelayConfig config) async {
    final checked = WakeRelayConfig.fromJson(config.toJson());
    if (!checked.isSecure) {
      throw const WakeRelayException('Choose the correct relay protocol.');
    }
    final failures = <String>[];
    for (final candidate in [
      if (checked.localEndpoint.isNotEmpty)
        SecureRelaySelection(checked.localEndpoint, true),
      if (checked.endpoint.isNotEmpty)
        SecureRelaySelection(checked.endpoint, false),
    ]) {
      RelayReply reply;
      try {
        reply = await request(
          checked,
          candidate.endpoint,
          candidate.local,
          null,
        );
      } on RelayCandidateException catch (e) {
        failures.add(e.message);
        continue;
      }
      final info = _decode(reply);
      if (info['protocol'] != 'wake-relay' ||
          info['major'] is! int ||
          info['major'] != 1 ||
          info['revision'] != '1-draft.1' ||
          info['relay_id'] != checked.relayIdentity ||
          info['features'] is! List ||
          !(info['features'] as List).every((v) => v is String) ||
          info['target_types'] is! List ||
          !(info['target_types'] as List).contains('mac') ||
          info['max_packet_burst'] is! int ||
          (info['max_packet_burst'] as int) < 1 ||
          (info['max_packet_burst'] as int) > 3) {
        throw const WakeRelayException(
          'Relay identity or protocol does not match the enrollment. No wake sent.',
        );
      }
      return candidate;
    }
    throw WakeRelayException(
      'Could not verify a configured relay address. ${failures.join(' ')}',
    );
  }

  Future<void> send(WakeRelayConfig config, String mac) async {
    final target = relayMac(mac);
    final selected = await check(config);
    final hex = WakeRelayConfig.newId();
    final id =
        '${hex.substring(0, 8)}-${hex.substring(8, 12)}-4${hex.substring(13, 16)}-'
        '8${hex.substring(17, 20)}-${hex.substring(20)}';
    // No catch/fallback path can return to candidate selection after this call.
    try {
      final value = _decode(
        await request(config, selected.endpoint, selected.local, {
          'request_id': id,
          'target': {'mac': target},
        }),
      );
      if (value['request_id'] != id ||
          value['result'] != 'packet_submitted' ||
          value['device_state'] != 'not_verified') {
        throw const WakeRelayException(
          'Relay did not confirm packet submission. It was not retried.',
        );
      }
    } catch (e) {
      throw WakeRelayException(
        'Wake delivery may be unconfirmed; no retry was sent. '
        '${e is WakeRelayException ? e.message : 'Check the PC before sending again.'}',
      );
    }
  }
}

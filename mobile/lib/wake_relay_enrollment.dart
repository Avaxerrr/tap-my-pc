import 'dart:convert';

import 'wake_relay.dart';

/// Trusted enrollment is data, never a URL to fetch or an instruction to execute.
/// Parsing neither sends credentials nor changes the selected PC's wake route.
class WakeRelayEnrollment {
  final String name, localEndpoint, remoteEndpoint;
  final String relayIdentity, spki, token;
  final List<String> macs;
  const WakeRelayEnrollment._({
    required this.name,
    required this.localEndpoint,
    required this.remoteEndpoint,
    required this.relayIdentity,
    required this.spki,
    required this.token,
    required this.macs,
  });

  static WakeRelayEnrollment parse(String raw) {
    const invalid = FormatException(
      'Use an enrollment QR or JSON file from your trusted relay. Never import its private key.',
    );
    if (raw.length > 8192 || utf8.encode(raw).length > 8192) throw invalid;
    dynamic value;
    try {
      value = jsonDecode(raw);
    } on FormatException {
      throw invalid;
    }
    if (value is! Map<String, dynamic> ||
        value.containsKey('private_key') ||
        value['format'] != 'wake-relay-enrollment-1-experimental' ||
        value['revision'] != '1-draft.1') {
      throw invalid;
    }
    String endpoint(String key) {
      final field = value[key];
      if (field == null || field == '') return '';
      if (field is! String) throw invalid;
      return secureRelayEndpoint(field);
    }

    final name = value['name'] ?? 'Wake device';
    if (name is! String ||
        name.trim().isEmpty ||
        name.length > 64 ||
        RegExp(r'[\x00-\x1f\x7f]').hasMatch(name)) {
      throw invalid;
    }
    final local = endpoint('local_endpoint');
    final remote = endpoint('remote_endpoint');
    // Validate identity and token using the exact existing transport rules.
    // Older physical USB exports may omit addresses; those are entered later.
    final checked = WakeRelayConfig.fromJson({
      'id': 'enrollment-validation',
      'name': name.trim(),
      'protocol': WakeRelayConfig.secureProtocol,
      'localEndpoint': local.isEmpty && remote.isEmpty
          ? 'https://192.0.2.1:9443'
          : local,
      'endpoint': remote,
      'relayIdentity': value['relay_id'],
      'spki': value['spki_sha256'],
      'token': value['token'],
    });
    final targets = value['macs'];
    if (targets != null && (targets is! List || targets.length > 12)) {
      throw invalid;
    }
    final macs = <String>[];
    for (final target in targets ?? const []) {
      if (target is! String) throw invalid;
      final normalized = relayMac(target);
      if (macs.contains(normalized)) throw invalid;
      macs.add(normalized);
    }
    return WakeRelayEnrollment._(
      name: checked.name,
      localEndpoint: local,
      remoteEndpoint: remote,
      relayIdentity: checked.relayIdentity,
      spki: checked.spki,
      token: checked.token,
      macs: List.unmodifiable(macs),
    );
  }

  String credentialJson() => jsonEncode({
    'relay_id': relayIdentity,
    'spki_sha256': spki,
    'token': token,
  });
}

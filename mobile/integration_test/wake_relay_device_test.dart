import 'dart:convert';

// Run only through tool/test-wake-relay.ps1, which selects an isolated debug
// application ID. Flutter uninstalls integration-test applications on cleanup.

import 'package:flutter_test/flutter_test.dart';
import 'package:flutter/services.dart';
import 'package:integration_test/integration_test.dart';
import 'package:tapmypc_mobile/wake_relay.dart';
import 'package:tapmypc_mobile/secure_wake_relay.dart';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  const fixture = String.fromEnvironment('TEST_RELAY_FIXTURE');
  const secureFixture = String.fromEnvironment('TEST_SECURE_RELAY_FIXTURE');
  testWidgets(
    'Native pinned HTTPS relay over local Wi-Fi and Tailscale',
    (tester) async {
      final data =
          jsonDecode(utf8.decode(base64Decode(secureFixture)))
              as Map<String, dynamic>;
      final config = WakeRelayConfig.fromJson(
        Map<String, dynamic>.from(data['config']),
      );
      const client = SecureWakeRelay();
      // Fictional target guard: no actual PC is woken by this device test.
      expect(data['mac'], '02:10:20:30:40:50');
      final local = WakeRelayConfig.fromJson({
        ...config.toJson(),
        'endpoint': '',
      });
      expect((await client.check(local)).local, true);
      await client.send(local, data['mac']);
      final remote = WakeRelayConfig.fromJson({
        ...config.toJson(),
        'localEndpoint': '',
      });
      if (data['legacy_endpoint'] != null) {
        final control = await const MethodChannel('dev.tapmypc/wake_relay')
            .invokeMapMethod<String, dynamic>('request', {
              'endpoint': data['legacy_endpoint'],
              'path': '/api/auth/challenge',
            });
        expect(
          control?['status'],
          200,
          reason: 'Legacy VPN reachability control',
        );
      }
      expect((await client.check(remote)).local, false);
      await client.send(remote, data['mac']);
      // The configured local candidate is a closed port; the same enrolled
      // identity must be verified through the remote endpoint before selection.
      final unavailable = WakeRelayConfig.fromJson({
        ...config.toJson(),
        'localEndpoint': '${Uri.parse(config.localEndpoint).replace(port: 1)}',
      });
      expect((await client.check(unavailable)).local, false);
      await expectLater(
        client.check(
          WakeRelayConfig.fromJson({...config.toJson(), 'spki': '0' * 64}),
        ),
        throwsA(
          isA<WakeRelayException>().having(
            (e) => e.message,
            'identity error',
            contains('identity'),
          ),
        ),
      );
      await expectLater(
        client.check(
          WakeRelayConfig.fromJson({
            ...config.toJson(),
            'token': data['revoked_token'],
          }),
        ),
        throwsA(
          isA<WakeRelayException>().having(
            (e) => e.message,
            'revoked',
            contains('rejected'),
          ),
        ),
      );
      await expectLater(
        client.send(local, '02:10:20:30:40:51'),
        throwsA(
          isA<WakeRelayException>().having(
            (e) => e.message,
            'target',
            contains('target'),
          ),
        ),
      );
    },
    skip: secureFixture.isEmpty,
  );
  testWidgets(
    'Native VPN-bound relay authentication and dummy wake submission',
    (tester) async {
      final data =
          jsonDecode(utf8.decode(base64Decode(fixture)))
              as Map<String, dynamic>;
      final config = WakeRelayConfig(
        id: 'temporary-validation',
        name: 'Temporary validation',
        endpoint: data['endpoint'],
        password: data['password'],
      );
      const client = RecoveryGatewayRelay();
      final targets = await client.targets(config);
      expect(targets.any((t) => t.mac == data['mac']), isTrue);
      await client.send(config, data['mac']);
      await expectLater(
        client.send(config, '02:10:20:30:40:51'),
        throwsA(
          isA<WakeRelayException>().having(
            (e) => e.message,
            'message',
            contains('not found'),
          ),
        ),
      );
    },
    skip: fixture.isEmpty,
  );
}

import 'dart:convert';

// Run only through tool/test-wake-relay.ps1, which selects an isolated debug
// application ID. Flutter uninstalls integration-test applications on cleanup.

import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:tapmypc_mobile/wake_relay.dart';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  const fixture = String.fromEnvironment('TEST_RELAY_FIXTURE');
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

import 'dart:convert';
import 'dart:io';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:tapmypc_mobile/connection.dart';
import 'package:tapmypc_mobile/main.dart';
import 'package:tapmypc_mobile/ui/app_theme.dart';
import 'refresh_test.dart' show FakePcApi, testProfile;

// Simulates PC acceptance followed by loss of the reply and the old route.
class LostPowerReplyApi extends FakePcApi {
  LostPowerReplyApi(super.profile);

  @override
  Future<dynamic> request(
    String path, {
    String method = 'GET',
    Object? body,
  }) async {
    if (path == '/power' && method == 'POST') {
      calls.add('$method $path');
      powerRequests.add(body);
      failures['/status'] = const SocketException('Old route disconnected.');
      throw const SocketException(
        'Reply lost after the PC accepted the action.',
      );
    }
    return super.request(path, method: method, body: body);
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() {
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(
      const MethodChannel('dev.tapmypc/discovery'),
      (_) async => null,
    );
    messenger.setMockMethodCallHandler(
      const MethodChannel('dev.tapmypc/app'),
      (_) async => {'version': 'test', 'build': 1},
    );
  });
  testWidgets(
    'Lost accepted power reply is never replayed after Tailscale recovery',
    (tester) async {
      final profile = testProfile.copy(
        tailscaleAddress: 'https://100.64.0.2:45831',
      );
      FlutterSecureStorage.setMockInitialValues({
        'tapmypc.profiles.v1': jsonEncode([profile.toJson()]),
        'tapmypc.selected.v1': profile.pin,
      });
      final original = LostPowerReplyApi(profile);
      final recovered = FakePcApi(
        profile.atAddress(profile.tailscaleEndpoint!),
      );
      await tester.pumpWidget(
        MaterialApp(
          theme: appTheme(AccentPalette.choices.first),
          home: RemotePage(
            createApi: (candidate) =>
                isTailscaleAddress(candidate.address) ? recovered : original,
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('Power').last);
      await tester.pumpAndSettle();
      final restart = find.widgetWithText(OutlinedButton, 'Restart').first;
      await tester.ensureVisible(restart);
      await tester.tap(restart);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Confirm'));
      await tester.pumpAndSettle();

      expect(original.powerRequests.single, {
        'action': 'Restart',
        'delaySeconds': 10,
        'confirmed': true,
      });
      expect(
        find.textContaining('No automatic retry was sent.'),
        findsOneWidget,
      );
      for (var tick = 0; tick < 8; tick++) {
        await tester.pump(const Duration(seconds: 2));
        await tester.pumpAndSettle();
      }
      expect(
        find.text('Connected to Test desktop · Tailscale'),
        findsOneWidget,
      );
      expect(original.powerRequests, hasLength(1));
      expect(recovered.powerRequests, isEmpty);
      expect(
        [
          ...original.calls,
          ...recovered.calls,
        ].where((call) => !call.startsWith('GET ')),
        ['POST /power'],
      );
      await tester.pumpWidget(const SizedBox.shrink());
      await tester.pump();
    },
  );
}

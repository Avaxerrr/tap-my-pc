import 'dart:convert';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:tapmypc_mobile/connection.dart';
import 'package:tapmypc_mobile/main.dart';
import 'package:tapmypc_mobile/ui/app_theme.dart';
import 'refresh_test.dart' show FakePcApi, testProfile;

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  testWidgets(
    'Alternative-only route changes are persisted and removed by verified status',
    (tester) async {
      FlutterSecureStorage.setMockInitialValues({
        'tapmypc.profiles.v1': jsonEncode([testProfile.toJson()]),
        'tapmypc.selected.v1': testProfile.pin,
      });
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
      final api = FakePcApi()
        ..networkConnection = {
          'localAddress': testProfile.address,
          'localCandidates': [testProfile.address, 'https://192.168.1.5:45831'],
        };
      await tester.pumpWidget(
        MaterialApp(
          theme: appTheme(AccentPalette.choices.first),
          home: RemotePage(createApi: (_) => api),
        ),
      );
      await tester.pumpAndSettle();
      final saved = (await const ProfileStore().load()).single;
      expect(saved.localCandidates, [
        testProfile.address,
        'https://192.168.1.5:45831',
      ]);
      expect(saved.token, testProfile.token);
      api.networkConnection = {
        'localAddress': testProfile.address,
        'localCandidates': [],
      };
      await tester.pump(const Duration(seconds: 2));
      await tester.pumpAndSettle();
      expect(
        (await const ProfileStore().load()).single.localCandidates,
        isEmpty,
      );
      await tester.pumpWidget(const SizedBox.shrink());
      await tester.pump();
    },
  );
}

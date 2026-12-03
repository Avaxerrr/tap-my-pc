import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'package:crypto/crypto.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:tapmypc_mobile/connection.dart';

void main() {
  for (final partialBody in [false, true]) {
    test(
      'A stalled ${partialBody ? 'body' : 'header'} releases the tunnel and never replays a command',
      () async {
        final fixture = jsonDecode(
          File('test/fixtures/tls_test_certificates.json').readAsStringSync(),
        )['fixtures']['valid'];
        final context = SecurityContext()
          ..useCertificateChainBytes(utf8.encode(fixture['certificate']))
          ..usePrivateKeyBytes(utf8.encode(fixture['privateKey']));
        final server = await HttpServer.bindSecure(
          InternetAddress.loopbackIPv4,
          0,
          context,
        );
        final release = Completer<void>();
        final paths = <String>[];
        final subscription = server.listen((request) async {
          paths.add(request.uri.path);
          try {
            await request.drain<void>();
            if (request.uri.path.endsWith('/stall')) {
              if (partialBody) {
                request.response.write('{"incomplete":');
                await request.response.flush();
              }
              await release.future;
            } else {
              request.response.write('{"ok":true}');
            }
            await request.response.close();
          } catch (_) {
            /* The test deliberately aborts the stalled request. */
          }
        });
        final der = base64Decode(
          (fixture['certificate'] as String).replaceAll(
            RegExp(r'-----[^-]+-----|\s'),
            '',
          ),
        );
        final profile = PcProfile(
          'Isolated PC',
          'https://192.0.2.10:45831',
          sha256.convert(der).toString(),
          'test-token',
        );
        final client = PcApi.tunnel(
          profile,
          server.port,
          requestTimeout: const Duration(milliseconds: 800),
        );
        try {
          expect(await client.request('/status'), {'ok': true});
          await expectLater(
            client.request('/stall', method: 'POST', body: {'test': true}),
            throwsA(isA<TimeoutException>()),
          );
          expect(await client.request('/status'), {'ok': true});
          expect(paths.where((p) => p.endsWith('/stall')), hasLength(1));
          expect(paths.where((p) => p.endsWith('/status')), hasLength(2));
        } finally {
          release.complete();
          client.close();
          await server.close(force: true);
          await subscription.cancel();
        }
      },
    );
  }
  test(
    'Parallel optional reads share one Bluetooth TLS stream and retain the LAN profile',
    () async {
      final fixture = jsonDecode(
        File('test/fixtures/tls_test_certificates.json').readAsStringSync(),
      )['fixtures']['valid'];
      final context = SecurityContext()
        ..useCertificateChainBytes(utf8.encode(fixture['certificate']))
        ..usePrivateKeyBytes(utf8.encode(fixture['privateKey']));
      final server = await HttpServer.bindSecure(
        InternetAddress.loopbackIPv4,
        0,
        context,
      );
      final ports = <int>{};
      final paths = <String>[];
      final subscription = server.listen((request) async {
        ports.add(request.connectionInfo!.remotePort);
        paths.add(request.uri.path);
        expect(
          request.headers.value(HttpHeaders.authorizationHeader),
          'Bearer isolated-test-token',
        );
        await Future<void>.delayed(const Duration(milliseconds: 20));
        request.response.headers.contentType = ContentType.json;
        if (request.uri.path.endsWith('/rate-limited')) {
          request.response.statusCode = 429;
          request.response.headers.set('retry-after', '2');
        }
        request.response.write(jsonEncode({'path': request.uri.path}));
        await request.response.close();
      });
      final der = base64Decode(
        (fixture['certificate'] as String).replaceAll(
          RegExp(r'-----[^-]+-----|\s'),
          '',
        ),
      );
      final profile = PcProfile(
        'Saved PC',
        'https://192.0.2.10:45831',
        sha256.convert(der).toString(),
        'isolated-test-token',
        bluetoothAddress: '10:6F:D9:9E:80:F0',
        connectionMode: 'bluetooth',
      );
      final client = PcApi.tunnel(profile, server.port);
      try {
        final results = await Future.wait(
          [
            '/status',
            '/monitors',
            '/audio/outputs',
            '/shortcuts',
          ].map((path) => client.request(path)),
        );
        expect(results, hasLength(4));
        expect(
          ports,
          hasLength(1),
          reason: 'One peer/service must not open concurrent RFCOMM streams.',
        );
        expect(paths.toSet(), hasLength(4));
        expect(paths, hasLength(4));
        await expectLater(
          client.request('/rate-limited'),
          throwsA(
            isA<PcApiException>()
                .having((e) => e.statusCode, 'status', 429)
                .having(
                  (e) => e.retryAfter,
                  'retry',
                  const Duration(seconds: 2),
                ),
          ),
        );
        await client.request('/status');
        expect(
          ports,
          hasLength(1),
          reason: 'Consumed HTTP errors must retain the healthy tunnel.',
        );
        expect(client.verifiedProfile.address, profile.address);
        expect(
          client.verifiedProfile.bluetoothAddress,
          profile.bluetoothAddress,
        );
        expect(client.verifiedProfile.connectionMode, 'bluetooth');
        expect(client.verifiedProfile.keyPin, isNotNull);
      } finally {
        client.close();
        await server.close(force: true);
        await subscription.cancel();
      }
    },
  );
}

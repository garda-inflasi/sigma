import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:garda_lapangan/data/services/device/token_vault_service.dart';
import 'package:garda_lapangan/data/services/sdk/generated/dart_token_vault.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  const channel = MethodChannel('plugins.it_nomads.com/flutter_secure_storage');
  final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;

  tearDown(() => messenger.setMockMethodCallHandler(channel, null));

  test('a broken keystore is an answer, not a crash', () async {
    messenger.setMockMethodCallHandler(channel, (_) => throw PlatformException(code: 'KeyStoreException'));
    expect(await const TokenVaultService().read('a'), const VaultAnswer.failed());
    expect(await const TokenVaultService().write('a', 'b'), const VaultAnswer.failed());
  });

  test('not even an error of the plugin crosses the bridge', () async {
    messenger.setMockMethodCallHandler(channel, (_) async => 7);
    expect(await const TokenVaultService().read('a'), const VaultAnswer.failed());
  });

  test('a missing key differs from a failure', () async {
    messenger.setMockMethodCallHandler(channel, (_) async => null);
    expect(await const TokenVaultService().read('a'), const VaultAnswer.done(null));
  });
}

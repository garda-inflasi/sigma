import 'package:flutter_secure_storage/flutter_secure_storage.dart';

import '../sdk/generated/dart_token_vault.dart';

/// Keychain on iOS, Keystore on Android. Holds the refresh token and the database keys, written only by the
/// SDK, and the setting of the app lock.
class TokenVaultService {
  const TokenVaultService([
    this._storage = const FlutterSecureStorage(
      // Readable by background sync after the first unlock, and never moved to another phone.
      iOptions: IOSOptions(accessibility: KeychainAccessibility.first_unlock_this_device),
      // A lost master key must not delete everything silently: the SDK decides what happens.
      aOptions: AndroidOptions(resetOnError: false),
    ),
  ]);

  final FlutterSecureStorage _storage;

  Future<VaultAnswer> read(String key) => _answer(() => _storage.read(key: key));

  /// For the app itself, which has to tell "nothing stored" from "cannot be read".
  Future<({String? value, bool isReadable})> readSetting(String key) async {
    try {
      return (value: await _storage.read(key: key), isReadable: true);
    } catch (_) {
      return (value: null, isReadable: false);
    }
  }

  /// Writing null deletes [key].
  Future<VaultAnswer> write(String key, String? value) => _answer(() async {
    await _storage.write(key: key, value: value);
    return null;
  });

  /// Nothing thrown may cross the bridge: Rust would panic. Its text may name keys, so it is not logged.
  Future<VaultAnswer> _answer(Future<String?> Function() action) async {
    try {
      return VaultAnswer.done(await action());
    } catch (_) {
      return const VaultAnswer.failed();
    }
  }
}

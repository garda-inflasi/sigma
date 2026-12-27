import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../services/sdk/generated/api/sdk.dart';
import '../../services/sdk/sdk_service.dart';

/// Changes to two-factor that is already on. Both need the password again.
abstract interface class TwoFactorRepository {
  Future<void> disable(String password);

  /// Shown once; the old codes stop working.
  Future<List<String>> createBackupCodes(String password);
}

final twoFactorRepositoryProvider = Provider<TwoFactorRepository>(
  (ref) => SdkTwoFactorRepository(() => ref.read(sdkProvider.future)),
);

class SdkTwoFactorRepository implements TwoFactorRepository {
  const SdkTwoFactorRepository(this._openSdk);

  final Future<Sdk> Function() _openSdk;

  @override
  Future<void> disable(String password) =>
      guardSdk(() async => (await _openSdk()).disableTwoFactor(password: password));

  @override
  Future<List<String>> createBackupCodes(String password) =>
      guardSdk(() async => (await _openSdk()).createBackupCodes(password: password));
}

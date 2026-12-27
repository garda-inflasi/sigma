import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../domain/models/app_lock.dart';
import '../../services/device/biometric_service.dart';
import '../../services/device/device_privacy_service.dart';
import '../../services/device/token_vault_service.dart';

/// Lock of the app on this phone. It hides the session and never changes it.
abstract interface class AppLockRepository {
  Future<AppLockSettings> settings();

  Future<void> save(AppLockSettings settings);

  Future<void> forget();

  Future<DeviceLock> deviceLock();

  /// Asks the phone, never the server, so it works offline. The PIN is always possible instead of a finger.
  Future<UnlockResult> authenticate(String reason);

  /// Keeps the content out of the app switcher.
  Future<void> hidePreview({required bool isHidden});

  /// Where a PIN or fingerprint is added.
  Future<void> openSecuritySettings();
}

final appLockRepositoryProvider = Provider<AppLockRepository>(
  (ref) => const PlatformAppLockRepository(BiometricService(), TokenVaultService(), DevicePrivacyService()),
);

class PlatformAppLockRepository implements AppLockRepository {
  const PlatformAppLockRepository(this._biometrics, this._vault, this._privacy);

  /// Next to the tokens, so nobody switches the lock off by editing a file.
  static const _key = 'app_lock';

  final BiometricService _biometrics;
  final TokenVaultService _vault;
  final DevicePrivacyService _privacy;

  @override
  Future<AppLockSettings> settings() async {
    final stored = await _vault.readSetting(_key);
    // Unreadable is not the same as switched off.
    if (!stored.isReadable) return const AppLockSettings(isOn: true);
    final delay = LockDelay.values.asNameMap()[stored.value];
    return delay == null ? const AppLockSettings() : AppLockSettings(isOn: true, delay: delay);
  }

  @override
  Future<void> save(AppLockSettings settings) =>
      _vault.write(_key, settings.isOn ? settings.delay.name : null);

  @override
  Future<void> forget() => _vault.write(_key, null);

  @override
  Future<DeviceLock> deviceLock() => _biometrics.deviceLock();

  @override
  Future<UnlockResult> authenticate(String reason) => _biometrics.authenticate(reason);

  @override
  Future<void> hidePreview({required bool isHidden}) => _privacy.setPreviewHidden(isHidden);

  @override
  Future<void> openSecuritySettings() => _privacy.openSecuritySettings();
}

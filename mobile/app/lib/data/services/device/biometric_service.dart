import 'package:flutter/services.dart';
import 'package:local_auth/local_auth.dart';
import 'package:local_auth_android/local_auth_android.dart';
import 'package:local_auth_darwin/local_auth_darwin.dart';

import '../../../domain/models/app_lock.dart';

/// Fingerprint, face, or the PIN of the phone. The system checks them; the app only hears yes or no.
class BiometricService {
  const BiometricService([this._plugin]);

  final LocalAuthentication? _plugin;

  LocalAuthentication get _auth => _plugin ?? LocalAuthentication();

  Future<DeviceLock> deviceLock() async {
    try {
      if (!await _auth.isDeviceSupported()) return DeviceLock.none;
      return (await _auth.getAvailableBiometrics()).isEmpty ? DeviceLock.pin : DeviceLock.biometric;
    } on PlatformException {
      // Not knowing must not open the app.
      return DeviceLock.pin;
    }
  }

  /// The system offers the PIN next to the finger, and asks for it after too many tries.
  Future<UnlockResult> authenticate(String reason) async {
    try {
      final isOwner = await _auth.authenticate(
        localizedReason: reason,
        authMessages: const [
          AndroidAuthMessages(signInTitle: 'Buka Garda Lapangan', signInHint: ''),
          IOSAuthMessages(localizedFallbackTitle: 'Pakai kode sandi HP'),
        ],
        sensitiveTransaction: false,
      );
      return isOwner ? UnlockResult.unlocked : UnlockResult.cancelled;
    } on LocalAuthException catch (error) {
      return switch (error.code) {
        LocalAuthExceptionCode.temporaryLockout ||
        LocalAuthExceptionCode.biometricLockout => UnlockResult.lockedOut,
        LocalAuthExceptionCode.noCredentialsSet ||
        LocalAuthExceptionCode.noBiometricsEnrolled ||
        LocalAuthExceptionCode.noBiometricHardware ||
        LocalAuthExceptionCode.uiUnavailable => UnlockResult.unavailable,
        _ => UnlockResult.cancelled,
      };
    } on PlatformException {
      return UnlockResult.unavailable;
    }
  }
}

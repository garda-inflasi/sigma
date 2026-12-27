import 'package:flutter/services.dart';

/// Screen capture and system settings, handled by `MainActivity` and `AppDelegate`.
class DevicePrivacyService {
  const DevicePrivacyService();

  static const _channel = MethodChannel('garda/device_privacy');

  /// Android: no screenshots or preview. iOS: covered in the app switcher.
  Future<void> setScreenPrivate(bool isPrivate) => _channel.invokeMethod('setScreenPrivate', isPrivate);

  /// Only the picture in the app switcher; screenshots stay possible where the phone can tell them apart.
  Future<void> setPreviewHidden(bool isHidden) => _channel.invokeMethod('setPreviewHidden', isHidden);

  /// Android: security settings. iOS allows no more than the settings of the app.
  Future<void> openSecuritySettings() => _channel.invokeMethod('openSecuritySettings');
}

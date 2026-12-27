import 'package:flutter/services.dart';

/// Screen capture and clipboard, handled by `MainActivity` and `AppDelegate`.
class DevicePrivacyService {
  const DevicePrivacyService();

  static const _channel = MethodChannel('garda/device_privacy');

  /// Android: no screenshots or preview. iOS: covered in the app switcher.
  Future<void> setScreenPrivate(bool isPrivate) => _channel.invokeMethod('setScreenPrivate', isPrivate);

  /// Hidden from previews and cleared after a minute.
  Future<void> copySensitive(String text) => _channel.invokeMethod('copySensitive', text);
}

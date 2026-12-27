import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../services/device/clipboard_service.dart';
import '../../services/device/device_privacy_service.dart';

abstract interface class DevicePrivacyRepository {
  /// Every call needs its [releaseScreen]; the screen opens up again after the last one.
  void protectScreen();

  void releaseScreen();

  Future<void> copySensitive(String text);
}

final devicePrivacyRepositoryProvider = Provider<DevicePrivacyRepository>(
  (ref) => PlatformDevicePrivacyRepository(const DevicePrivacyService(), const ClipboardService()),
);

class PlatformDevicePrivacyRepository implements DevicePrivacyRepository {
  PlatformDevicePrivacyRepository(this._service, this._clipboard);

  final DevicePrivacyService _service;
  final ClipboardService _clipboard;

  /// Two private screens overlap while one slides over the other.
  int _screens = 0;

  @override
  void protectScreen() {
    if (_screens++ == 0) _service.setScreenPrivate(true).ignore();
  }

  @override
  void releaseScreen() {
    if (--_screens == 0) _service.setScreenPrivate(false).ignore();
  }

  @override
  Future<void> copySensitive(String text) => _clipboard.copySensitive(text);
}

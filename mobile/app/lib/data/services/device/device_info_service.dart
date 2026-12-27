import 'dart:io';

import 'package:device_info_plus/device_info_plus.dart';

class DeviceInfoService {
  const DeviceInfoService();

  /// Model for the list of devices, e.g. `Samsung SM-A546E`. Never the name the owner gave the phone.
  Future<String?> modelName() async {
    try {
      final plugin = DeviceInfoPlugin();
      if (Platform.isIOS) return (await plugin.iosInfo).modelName;
      final android = await plugin.androidInfo;
      return '${android.manufacturer} ${android.model}';
    } on Exception {
      return null;
    }
  }
}

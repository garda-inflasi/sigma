import 'package:garda_lapangan/data/repositories/device/device_privacy_repository.dart';

class FakeDevicePrivacyRepository implements DevicePrivacyRepository {
  int protectedScreens = 0;
  final copied = <String>[];

  @override
  void protectScreen() => protectedScreens++;
  @override
  void releaseScreen() => protectedScreens--;
  @override
  Future<void> copySensitive(String text) async => copied.add(text);
}

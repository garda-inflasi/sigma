import 'package:garda_lapangan/data/repositories/security/app_lock_repository.dart';
import 'package:garda_lapangan/domain/models/app_lock.dart';

class FakeAppLockRepository implements AppLockRepository {
  AppLockSettings stored = const AppLockSettings();

  /// Most tests are not about the lock, so the phone has none.
  DeviceLock lock = DeviceLock.none;
  UnlockResult answer = UnlockResult.unlocked;
  final reasons = <String>[];
  bool isPreviewHidden = false;
  int openedSettings = 0;
  bool isForgotten = false;

  @override
  Future<AppLockSettings> settings() async => stored;
  @override
  Future<void> save(AppLockSettings settings) async => stored = settings;
  @override
  Future<void> forget() async => isForgotten = true;
  @override
  Future<DeviceLock> deviceLock() async => lock;

  @override
  Future<UnlockResult> authenticate(String reason) async {
    reasons.add(reason);
    return answer;
  }

  @override
  Future<void> hidePreview({required bool isHidden}) async => isPreviewHidden = isHidden;
  @override
  Future<void> openSecuritySettings() async => openedSettings++;
}

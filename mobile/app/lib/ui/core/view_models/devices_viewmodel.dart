import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../data/repositories/auth/auth_repository.dart';
import '../../../data/repositories/security/session_repository.dart';
import '../../../domain/models/account_activity.dart';
import '../../../domain/models/app_failure.dart';

/// Where this account is signed in. Never kept on the phone, so it needs a signal.
final devicesViewModelProvider = AsyncNotifierProvider<DevicesViewModel, List<DeviceSession>>(
  DevicesViewModel.new,
  retry: (_, _) => null,
);

class DevicesViewModel extends AsyncNotifier<List<DeviceSession>> {
  SessionRepository get _repository => ref.read(sessionRepositoryProvider);

  @override
  Future<List<DeviceSession>> build() async {
    final accountId = ref.watch(sessionProvider.select((session) => session.accountId));
    return accountId == null ? const [] : await _repository.loadSessions();
  }

  void reload() => ref.invalidateSelf();

  /// Null when the server signed it out. The row stays until [forget], so it can leave visibly.
  Future<String?> revoke(DeviceSession session) => _attempt(() => _repository.revoke(session.id));

  Future<String?> revokeOthers() => _attempt(() async {
    await _repository.revokeOthers();
    _keep((session) => session.isThisDevice);
  });

  void forget(DeviceSession gone) => _keep((session) => session.id != gone.id);

  void _keep(bool Function(DeviceSession session) test) {
    final sessions = state.value;
    if (ref.mounted && sessions != null) state = AsyncData(sessions.where(test).toList());
  }

  Future<String?> _attempt(Future<void> Function() action) async {
    try {
      await action();
      return null;
    } on AppFailure catch (failure) {
      return failure.isOffline ? 'Butuh sinyal untuk mencabut sesi.' : failure.message;
    }
  }
}

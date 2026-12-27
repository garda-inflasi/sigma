import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../data/repositories/auth/auth_repository.dart';
import '../../../data/repositories/push/push_repository.dart';
import '../../../domain/models/app_notification.dart';
import '../../core/view_models/sync_status_viewmodel.dart';

final receivedNotificationProvider = StreamProvider<AppNotification>(
  (ref) => ref.watch(pushRepositoryProvider).watchReceived(),
);

final pushViewModelProvider = NotifierProvider<PushViewModel, void>(PushViewModel.new);

/// Keeps the registration of this phone in step with who is signed in.
class PushViewModel extends Notifier<void> {
  /// One change after the other, so an old account never ends up registered last.
  Future<void> _work = Future.value();

  PushRepository get _repository => ref.read(pushRepositoryProvider);

  @override
  void build() {
    ref.listen(sessionProvider.select((session) => session.accountId), (previous, accountId) {
      if (previous != null && previous != accountId) _then(_repository.forget);
      if (previous != null && accountId != null) _then(_repository.register);
    });
    ref.listen(syncStatusProvider.select((status) => status.isOnline), (_, isOnline) {
      if (isOnline && ref.read(sessionProvider).accountId != null) register();
    });
  }

  void register() => _then(_repository.register);

  Future<bool> shouldAskPermission() => _repository.shouldAskPermission();

  Future<void> answerPermission({required bool isWanted}) => _repository.answerPermission(isWanted: isWanted);

  void _then(Future<void> Function() action) => _work = _work.then((_) => action()).catchError((_) {});
}

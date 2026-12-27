import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../data/repositories/auth/auth_repository.dart';
import '../../../data/repositories/code_of_conduct/code_of_conduct_repository.dart';
import '../../../data/repositories/performance/performance_repository.dart';
import '../../../data/repositories/security/app_lock_repository.dart';
import '../../../data/repositories/sync/sync_repository.dart';
import '../../../domain/models/app_failure.dart';
import '../../../domain/models/code_of_conduct.dart';
import '../../../domain/models/performance.dart';
import '../../core/view_models/form_status.dart';

final performanceViewModelProvider = AsyncNotifierProvider<PerformanceViewModel, Performance>(
  PerformanceViewModel.new,
  retry: (_, _) => null,
);

class PerformanceViewModel extends AsyncNotifier<Performance> {
  @override
  Future<Performance> build() async {
    ref.watch(sessionProvider.select((session) => session.accountId));
    // What was just sent counts.
    ref.listen(syncQueueProvider.select((queue) => queue.value?.lastSyncedAt), (_, _) => refresh().ignore());
    final repository = ref.read(performanceRepositoryProvider);
    final known = await repository.cached();
    if (known == null) return repository.load();
    Future.microtask(refresh);
    return known;
  }

  Future<void> refresh() async {
    try {
      final performance = await ref.read(performanceRepositoryProvider).load();
      if (ref.mounted) state = AsyncData(performance);
    } on AppFailure {
      // The last numbers stay, with their time.
    }
  }
}

/// As this phone knows it; read again when the officer returns from it.
final codeOfConductStatusProvider = FutureProvider.autoDispose<CodeOfConduct?>(
  (ref) => ref.watch(codeOfConductRepositoryProvider).cached(),
  retry: (_, _) => null,
);

final eraseDataViewModelProvider = NotifierProvider.autoDispose<EraseDataViewModel, FormStatus>(
  EraseDataViewModel.new,
);

class EraseDataViewModel extends Notifier<FormStatus> with FormSubmission {
  /// Deletes everything of this account from the phone, prices that were not sent included. Works offline.
  Future<bool> erase() {
    final auth = ref.read(authRepositoryProvider);
    final sync = ref.read(syncRepositoryProvider);
    final appLock = ref.read(appLockRepositoryProvider);
    return submit(() async {
      await auth.eraseLocalData();
      sync.stop().ignore();
      appLock.forget().ignore();
    });
  }
}

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../data/repositories/auth/auth_repository.dart';
import '../../../data/repositories/sync/sync_repository.dart';
import '../../../domain/models/app_failure.dart';
import '../../../domain/models/sync_overview.dart';
import '../../core/view_models/form_status.dart';

final signOutViewModelProvider = NotifierProvider.autoDispose<SignOutViewModel, FormStatus>(
  SignOutViewModel.new,
);

class SignOutViewModel extends Notifier<FormStatus> with FormSubmission {
  /// [discardQueue] deletes what was not sent; the officer must have asked for exactly that.
  Future<bool> signOut({required bool isEverywhere, bool discardQueue = false}) {
    final auth = ref.read(authRepositoryProvider);
    final sync = ref.read(syncRepositoryProvider);
    return submit(() async {
      await (isEverywhere
          ? auth.signOutEverywhere(discardQueue: discardQueue)
          : auth.signOut(discardQueue: discardQueue));
      sync.stop().ignore();
    }, offlineMessage: 'Butuh sinyal untuk keluar dari semua perangkat.');
  }

  /// Signs out only once everything has arrived.
  Future<bool> syncAndSignOut({required bool isEverywhere}) async {
    final sync = ref.read(syncRepositoryProvider);
    final isSent = await submit(() async {
      final result = await sync.syncNow(SyncTrigger.manual);
      final left = await sync.watchQueue().first;
      if (left.hasWork) {
        throw AppFailure(
          result.message ??
              'Masih ada ${left.unsentCount} entri yang belum terkirim. Lihat Sinkronisasi untuk alasannya.',
        );
      }
    }, offlineMessage: 'Butuh sinyal untuk sinkron.');
    return isSent && await signOut(isEverywhere: isEverywhere);
  }
}

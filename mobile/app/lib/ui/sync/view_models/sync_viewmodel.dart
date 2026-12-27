import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../data/repositories/sync/sync_repository.dart';
import '../../../domain/models/app_failure.dart';
import '../../../domain/models/sync_overview.dart';
import '../../core/view_models/sync_status_viewmodel.dart';

/// Whether a round that the officer asked for is still running.
final syncViewModelProvider = NotifierProvider<SyncViewModel, bool>(SyncViewModel.new);

/// What to tell the officer, and whether it is good news.
typedef SyncMessage = ({String text, bool isSuccess});

class SyncViewModel extends Notifier<bool> {
  @override
  bool build() => false;

  SyncRepository get _repository => ref.read(syncRepositoryProvider);

  /// "Sinkron sekarang". Null when a round was running already.
  Future<SyncMessage?> syncNow() async {
    if (state) return null;
    final status = ref.read(syncStatusProvider);
    if (!status.isOnline) return (text: 'Belum ada sinyal. Data tetap aman di HP.', isSuccess: false);
    if (!status.queue.hasWork) return (text: 'Semua data sudah terkirim', isSuccess: true);
    state = true;
    try {
      return _message(await _repository.syncNow(SyncTrigger.manual));
    } on AppFailure catch (failure) {
      return (text: failure.message, isSuccess: false);
    } finally {
      if (ref.mounted) state = false;
    }
  }

  /// After the signal came back, or when the app opens. Speaks only when something happened.
  Future<SyncMessage?> syncOnItsOwn(SyncTrigger trigger) async {
    try {
      final hadWork = ref.read(syncStatusProvider).queue.hasWork;
      final result = await _repository.syncNow(trigger);
      final hasNews =
          result.notices.isNotEmpty ||
          (trigger == SyncTrigger.signalRestored && hadWork && result.outcome == SyncOutcome.finished);
      return hasNews ? _message(result) : null;
    } on AppFailure {
      // The queue shows what is left; nobody asked for this round.
      return null;
    }
  }

  Future<void> prepare() async {
    try {
      await _repository.prepare();
    } on AppFailure {
      // Tried again at the next start.
    }
  }

  Future<String> setAutomatic({required bool isAutomatic}) async {
    try {
      await _repository.setAutomatic(isAutomatic: isAutomatic);
    } on AppFailure catch (failure) {
      return failure.message;
    }
    if (isAutomatic) _repository.syncNow(SyncTrigger.automatic).ignore();
    return isAutomatic ? 'Sinkron otomatis aktif' : 'Sinkron otomatis mati · pakai tombol manual';
  }

  /// Null when it worked.
  Future<String?> setPhotosNeedWifi({required bool isNeeded}) async {
    try {
      await _repository.setPhotosNeedWifi(isNeeded: isNeeded);
    } on AppFailure catch (failure) {
      return failure.message;
    }
    // Photos that waited for Wi-Fi may go now.
    if (!isNeeded) _repository.syncNow(SyncTrigger.automatic).ignore();
    return null;
  }

  void requestReminderPermission() => _repository.requestReminderPermission().ignore();

  SyncMessage _message(SyncResult result) => result.notices.isNotEmpty
      ? (text: result.notices.first, isSuccess: false)
      : switch (result.outcome) {
          SyncOutcome.finished => (text: 'Semua data terkirim', isSuccess: true),
          SyncOutcome.interrupted || SyncOutcome.skipped => (
            text: result.message ?? 'Belum semua terkirim. Data tetap aman di HP.',
            isSuccess: false,
          ),
        };
}

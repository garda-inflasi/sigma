import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../data/repositories/reference_data/reference_data_repository.dart';
import '../../../data/repositories/sync/sync_repository.dart';
import '../../../data/repositories/tasks/task_repository.dart';
import '../../../domain/models/app_failure.dart';
import '../../../domain/models/reference_data.dart';
import '../../../domain/models/sync_overview.dart';
import '../../../domain/models/task.dart';

class TaskDetailState {
  const TaskDetailState({required this.detail, this.market});

  final TaskDetail detail;
  final Market? market;

  /// What still needs a price comes first; the order within both parts stays.
  List<TaskItem> get items => [
    for (final item in detail.items)
      if (item.needsPrice) item,
    for (final item in detail.items)
      if (!item.needsPrice) item,
  ];

  TaskItem? get next => detail.items.where((item) => item.needsPrice).firstOrNull;
  int get missingCount => detail.items.where((item) => item.needsPrice).length;
}

final taskDetailViewModelProvider = AsyncNotifierProvider.autoDispose
    .family<TaskDetailViewModel, TaskDetailState, String>(TaskDetailViewModel.new, retry: (_, _) => null);

class TaskDetailViewModel extends AsyncNotifier<TaskDetailState> {
  TaskDetailViewModel(this.taskId);

  final String taskId;

  @override
  Future<TaskDetailState> build() async {
    final repository = ref.read(taskRepositoryProvider);
    ref.listen(syncQueueProvider, (_, _) => _showCached());
    final known = await repository.cachedDetail(taskId);
    final detail = known ?? await repository.loadDetail(taskId);
    final data = await ref.read(referenceDataRepositoryProvider).cached();
    if (known != null) _refresh().ignore();
    return TaskDetailState(detail: detail, market: data?.market(detail.task.marketId));
  }

  void retry() => ref.invalidateSelf();

  /// Works offline. Null when it worked, otherwise the reason.
  Future<String?> complete() async {
    try {
      await ref.read(taskRepositoryProvider).complete(taskId);
    } on AppFailure catch (failure) {
      return failure.message;
    }
    ref.read(syncRepositoryProvider).syncNow(SyncTrigger.automatic).ignore();
    return null;
  }

  Future<void> _refresh() async {
    try {
      _show(await ref.read(taskRepositoryProvider).loadDetail(taskId));
    } on AppFailure {
      // The checklist on the phone is good enough.
    }
  }

  Future<void> _showCached() async {
    try {
      _show(await ref.read(taskRepositoryProvider).cachedDetail(taskId));
    } on AppFailure {
      // What is on the screen stays.
    }
  }

  void _show(TaskDetail? detail) {
    final current = ref.mounted ? state.value : null;
    if (detail != null && current != null) {
      state = AsyncData(TaskDetailState(detail: detail, market: current.market));
    }
  }
}

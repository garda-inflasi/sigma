import 'package:clock/clock.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../data/repositories/auth/auth_repository.dart';
import '../../../data/repositories/sync/sync_repository.dart';
import '../../../data/repositories/tasks/task_repository.dart';
import '../../../domain/models/app_failure.dart';
import '../../../domain/models/task.dart';
import '../../core/formatters.dart';

class TasksState {
  const TasksState({required this.tasks, this.filter});

  /// Late ones first, then by due time; finished ones last.
  final List<FieldTask> tasks;

  /// Null shows every task.
  final TaskStatus? filter;

  List<FieldTask> get shown => [
    for (final task in tasks)
      if (filter == null || task.status == filter) task,
  ];

  int count(TaskStatus? status) =>
      status == null ? tasks.length : tasks.where((task) => task.status == status).length;

  int get completedCount => _today.fold(0, (sum, task) => sum + task.completedCount);
  int get target => _today.fold(0, (sum, task) => sum + task.target);

  /// The server also returns what was finished on earlier days; that is no longer part of the target.
  Iterable<FieldTask> get _today =>
      tasks.where((task) => task.status != TaskStatus.completed || isSameDay(task.dueAt, clock.now()));

  /// Not finished yet, nearest first.
  List<FieldTask> get active => [
    for (final task in tasks)
      if (task.status != TaskStatus.completed) task,
  ];

  /// The next due time that can still be met.
  FieldTask? get nextDue => active.where((task) => task.status != TaskStatus.overdue).firstOrNull;
}

final tasksViewModelProvider = AsyncNotifierProvider<TasksViewModel, TasksState>(
  TasksViewModel.new,
  retry: (_, _) => null,
);

class TasksViewModel extends AsyncNotifier<TasksState> {
  TaskRepository get _repository => ref.read(taskRepositoryProvider);

  @override
  Future<TasksState> build() async {
    ref.watch(sessionProvider.select((session) => session.accountId));
    // Prices on this phone count, so every change of the queue may change a task.
    ref.listen(syncQueueProvider, (previous, current) {
      final (before, after) = (previous?.value?.lastSyncedAt, current.value?.lastSyncedAt);
      // A finished round may have closed a task; only the server knows.
      after != null && before != after ? refresh().ignore() : _showCached();
    });
    final known = await _repository.cached();
    if (known == null) return TasksState(tasks: _sorted(await _repository.load()));
    refresh().ignore();
    return TasksState(tasks: _sorted(known));
  }

  /// Pulling down. Null when it worked, otherwise what to tell the officer.
  Future<String?> refresh() async {
    try {
      final tasks = await _repository.load();
      await _show(tasks);
      return null;
    } on AppFailure catch (failure) {
      return failure.isOffline ? 'Belum ada sinyal. Data terakhir ditampilkan.' : failure.message;
    }
  }

  void retry() => ref.invalidateSelf();

  void select(TaskStatus? filter) {
    final current = state.value;
    if (current == null) return;
    state = AsyncData(TasksState(tasks: current.tasks, filter: filter));
  }

  Future<void> _showCached() async {
    if (state.value == null) return;
    try {
      final known = await _repository.cached();
      if (known != null) await _show(known);
    } on AppFailure {
      // What is on the screen stays.
    }
  }

  Future<void> _show(List<FieldTask> tasks) async {
    if (!ref.mounted) return;
    await future;
    if (!ref.mounted) return;
    state = AsyncData(TasksState(tasks: _sorted(tasks), filter: state.value?.filter));
  }

  static List<FieldTask> _sorted(List<FieldTask> tasks) {
    int rank(FieldTask task) => switch (task.status) {
      TaskStatus.overdue => 0,
      TaskStatus.notStarted || TaskStatus.inProgress => 1,
      TaskStatus.completed => 2,
    };
    return [...tasks]..sort((a, b) {
      final byRank = rank(a).compareTo(rank(b));
      return byRank != 0 ? byRank : a.dueAt.compareTo(b.dueAt);
    });
  }
}

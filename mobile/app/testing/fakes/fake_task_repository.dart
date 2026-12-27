import 'package:garda_lapangan/data/repositories/tasks/task_repository.dart';
import 'package:garda_lapangan/domain/models/app_failure.dart';
import 'package:garda_lapangan/domain/models/task.dart';

import '../models/sample_data.dart';

class FakeTaskRepository implements TaskRepository {
  List<FieldTask>? tasks = SampleData.tasks();

  /// Checklists by task id; a task without one only has unfilled commodities.
  final items = <String, List<TaskItem>>{'pny': SampleData.checklist()};
  AppFailure? failure;
  int loads = 0;
  final completed = <String>[];

  /// What a saved price does to the checklist.
  void record(String taskId, String commodityId, int price, String localId) {
    items[taskId] = [
      for (final item in items[taskId]!)
        item.commodityId == commodityId
            ? TaskItem(
                commodityId: item.commodityId,
                name: item.name,
                unit: item.unit,
                state: TaskItemState.onPhone,
                price: price,
                localId: localId,
              )
            : item,
    ];
    _replace(taskId);
  }

  void _replace(String taskId, {bool isCompletionQueued = false}) => tasks = [
    for (final task in tasks!)
      task.id != taskId
          ? task
          : FieldTask(
              id: task.id,
              marketId: task.marketId,
              marketName: task.marketName,
              status: task.status,
              completedCount: items[taskId]!.where((item) => !item.needsPrice).length,
              target: task.target,
              dueAt: task.dueAt,
              isCompletionQueued: isCompletionQueued,
            ),
  ];

  @override
  Future<List<FieldTask>?> cached() async => tasks;

  @override
  Future<List<FieldTask>> load() async {
    loads++;
    if (failure case final failure?) throw failure;
    return tasks ??= SampleData.tasks();
  }

  @override
  Future<TaskDetail?> cachedDetail(String taskId) async {
    final task = tasks?.where((task) => task.id == taskId).firstOrNull;
    if (task == null) return null;
    return TaskDetail(
      task,
      items[taskId] ??= [
        for (final commodity in SampleData.commodities.take(task.target))
          TaskItem(commodityId: commodity.id, name: commodity.name, unit: commodity.unit),
      ],
    );
  }

  @override
  Future<TaskDetail> loadDetail(String taskId) async =>
      await cachedDetail(taskId) ?? (throw const AppFailure('Tugas tidak ditemukan.'));

  @override
  Future<void> complete(String taskId) async {
    completed.add(taskId);
    _replace(taskId, isCompletionQueued: true);
  }

  @override
  Future<OfficerProfile?> profile() async => SampleData.profile;
}

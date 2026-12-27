import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../domain/models/task.dart';
import '../../services/sdk/generated/api/sdk.dart';
import '../../services/sdk/sdk_converters.dart';
import '../../services/sdk/sdk_service.dart';

/// Tasks of the officer. Prices on this phone already count, whether or not they were sent.
abstract interface class TaskRepository {
  /// Null when the tasks were never loaded.
  Future<List<FieldTask>?> cached();

  /// Falls back to the cache without a signal.
  Future<List<FieldTask>> load();

  Future<TaskDetail?> cachedDetail(String taskId);

  Future<TaskDetail> loadDetail(String taskId);

  /// Works offline: sent after all prices of the task.
  Future<void> complete(String taskId);

  Future<OfficerProfile?> profile();
}

final taskRepositoryProvider = Provider<TaskRepository>(
  (ref) => SdkTaskRepository(() => ref.read(sdkProvider.future)),
);

class SdkTaskRepository implements TaskRepository {
  const SdkTaskRepository(this._openSdk);

  final Future<Sdk> Function() _openSdk;

  @override
  Future<List<FieldTask>?> cached() => guardSdk(() async {
    final known = await (await _openSdk()).cachedTasks();
    return known == null ? null : [for (final task in known.tasks) task.toDomain()];
  });

  @override
  Future<List<FieldTask>> load() => guardSdk(() async {
    final loaded = await (await _openSdk()).loadTasks();
    return [for (final task in loaded.tasks) task.toDomain()];
  });

  @override
  Future<TaskDetail?> cachedDetail(String taskId) =>
      guardSdk(() async => (await (await _openSdk()).cachedTaskDetail(taskId: taskId))?.toDomain());

  @override
  Future<TaskDetail> loadDetail(String taskId) =>
      guardSdk(() async => (await (await _openSdk()).loadTaskDetail(taskId: taskId)).toDomain());

  @override
  Future<void> complete(String taskId) =>
      guardSdk(() async => (await _openSdk()).completeTask(taskId: taskId));

  @override
  Future<OfficerProfile?> profile() => guardSdk(() async {
    final profile = await (await _openSdk()).loadProfile();
    if (profile == null) return null;
    return OfficerProfile(
      name: profile.name,
      regencyCode: profile.regencyCode,
      regencyName: profile.regencyName,
    );
  });
}

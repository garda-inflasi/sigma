import 'price_entry.dart';

enum TaskStatus { notStarted, inProgress, overdue, completed }

class FieldTask {
  const FieldTask({
    required this.id,
    required this.marketId,
    required this.marketName,
    this.priceType = PriceType.retail,
    required this.status,
    required this.completedCount,
    required this.target,
    required this.dueAt,
    this.isCompletionQueued = false,
  });

  final String id;
  final String marketId;
  final String marketName;
  final PriceType priceType;

  /// Counted from the due time at the moment of reading, so also right while offline.
  final TaskStatus status;

  /// Includes prices that are still on this phone.
  final int completedCount;
  final int target;
  final DateTime dueAt;

  /// Marked as finished, waiting for a signal.
  final bool isCompletionQueued;
}

enum TaskItemState { notFilled, rejected, onPhone, photoPending, onServer }

class TaskItem {
  const TaskItem({
    required this.commodityId,
    required this.name,
    required this.unit,
    this.state = TaskItemState.notFilled,
    this.serverStatus,
    this.price,
    this.localId,
    this.serverId,
  });

  final String commodityId;
  final String name;
  final String unit;
  final TaskItemState state;

  /// Only with [TaskItemState.onServer].
  final ServerStatus? serverStatus;
  final int? price;
  final String? localId;
  final String? serverId;

  /// A refused price has to be recorded again.
  bool get needsPrice => state == TaskItemState.notFilled || state == TaskItemState.rejected;
}

class TaskDetail {
  const TaskDetail(this.task, this.items);

  final FieldTask task;
  final List<TaskItem> items;
}

class OfficerProfile {
  const OfficerProfile({required this.name, this.regencyCode, this.regencyName});

  final String name;
  final String? regencyCode;
  final String? regencyName;

  String get firstName => name.trim().split(RegExp(r'\s+')).first;

  String get initials {
    final words = name.trim().split(RegExp(r'\s+')).where((word) => word.isNotEmpty);
    return words.take(2).map((word) => word[0].toUpperCase()).join();
  }
}

/// Asks Tugas to open the sheet of a task, e.g. right after a price was saved.
class OpenTaskRequest {
  OpenTaskRequest(this.taskId);

  final String taskId;
}

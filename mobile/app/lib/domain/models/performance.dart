/// What the officer did this month, as counted by the server.
class Performance {
  const Performance({
    required this.month,
    required this.sentEntries,
    this.completedTasksPercent,
    this.onTimePercent,
    this.acceptedEntriesPercent,
    required this.updatedAt,
    this.isFromCache = false,
  });

  /// Year and month, e.g. `2026-12`.
  final String month;
  final int sentEntries;

  /// Percentages are null while there is nothing to count yet, which is not the same as 0%.
  final double? completedTasksPercent;
  final double? onTimePercent;
  final double? acceptedEntriesPercent;
  final DateTime updatedAt;
  final bool isFromCache;
}

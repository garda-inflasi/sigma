import 'price_entry.dart';

/// Everything the screens show about the queue. One source, so no two numbers can disagree.
class SyncOverview {
  const SyncOverview({
    this.entries = const [],
    this.isRunning = false,
    this.sent = 0,
    this.total = 0,
    this.unsentCount = 0,
    this.waitingJobCount = 0,
    this.conflictCount = 0,
    this.lastSyncedAt,
    this.isAutomatic = true,
    this.doPhotosNeedWifi = false,
    this.isAcceptanceRequired = false,
  });

  /// Unsent entries, conflicts, and what was recorded today. Oldest first.
  final List<PriceEntry> entries;
  final bool isRunning;
  final int sent;
  final int total;

  /// Entries whose price or photo is only on this phone.
  final int unsentCount;

  /// Work besides prices, e.g. a finished task.
  final int waitingJobCount;
  final int conflictCount;
  final DateTime? lastSyncedAt;
  final bool isAutomatic;
  final bool doPhotosNeedWifi;
  final bool isAcceptanceRequired;

  bool get hasWork => unsentCount > 0 || waitingJobCount > 0;

  /// Only photos are left, and they wait for Wi-Fi on purpose.
  bool get isWaitingForWifi =>
      unsentCount > 0 &&
      waitingJobCount == 0 &&
      entries
          .where((entry) => entry.isInQueue)
          .every(
            (entry) =>
                entry.state == EntryState.photoPending && entry.photoState == PhotoState.waitingForWifi,
          );

  List<PriceEntry> get conflicts => [
    for (final entry in entries)
      if (entry.state == EntryState.conflict) entry,
  ];
}

enum SyncTrigger { manual, automatic, signalRestored, background }

enum SyncOutcome {
  finished,

  /// Something is left and is tried again later.
  interrupted,

  /// Automatic sync is switched off, or there was nothing to send.
  skipped,
}

class SyncResult {
  const SyncResult(this.outcome, {this.notices = const [], this.message});

  final SyncOutcome outcome;

  /// Ready to show, e.g. a change that came too late.
  final List<String> notices;

  /// Why the round stopped.
  final String? message;
}

/// What became of a price in the first seconds after saving.
enum DeliveryState { accepted, conflict, rejected, waiting }

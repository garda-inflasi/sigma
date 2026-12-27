import 'dart:async';

import 'package:garda_lapangan/data/repositories/sync/sync_repository.dart';
import 'package:garda_lapangan/domain/models/network_state.dart';
import 'package:garda_lapangan/domain/models/price_entry.dart';
import 'package:garda_lapangan/domain/models/sync_overview.dart';

class FakeSyncRepository implements SyncRepository {
  var _queue = const SyncOverview();
  var _network = NetworkState.wifi;
  final _queues = StreamController<SyncOverview>.broadcast();
  final _networks = StreamController<NetworkState>.broadcast();

  final triggers = <SyncTrigger>[];
  final delivered = <String>[];
  final sentPhotos = <String>[];
  DeliveryState delivery = DeliveryState.waiting;
  SyncResult result = const SyncResult(SyncOutcome.finished);

  /// Whether a round empties the queue.
  bool isServerReachable = true;
  int preparations = 0;
  int stops = 0;
  int permissionRequests = 0;

  SyncOverview get queue => _queue;
  set queue(SyncOverview queue) => _queues.add(_queue = queue);

  NetworkState get network => _network;
  set network(NetworkState network) => _networks.add(_network = network);

  /// A queue with the counts that belong to [entries].
  void hold(List<PriceEntry> entries, {bool? isAutomatic, bool isAcceptanceRequired = false}) =>
      queue = overview(
        entries,
        isAutomatic: isAutomatic ?? _queue.isAutomatic,
        doPhotosNeedWifi: _queue.doPhotosNeedWifi,
        isAcceptanceRequired: isAcceptanceRequired,
      );

  static SyncOverview overview(
    List<PriceEntry> entries, {
    bool isRunning = false,
    int sent = 0,
    bool isAutomatic = true,
    bool doPhotosNeedWifi = false,
    bool isAcceptanceRequired = false,
    DateTime? lastSyncedAt,
  }) {
    final unsent = entries.where((entry) => entry.isInQueue).length;
    return SyncOverview(
      entries: entries,
      isRunning: isRunning,
      sent: sent,
      total: isRunning ? unsent : 0,
      unsentCount: unsent,
      conflictCount: entries.where((entry) => entry.state == EntryState.conflict).length,
      isAutomatic: isAutomatic,
      doPhotosNeedWifi: doPhotosNeedWifi,
      isAcceptanceRequired: isAcceptanceRequired,
      lastSyncedAt: lastSyncedAt,
    );
  }

  @override
  Stream<SyncOverview> watchQueue() async* {
    yield _queue;
    yield* _queues.stream;
  }

  @override
  Stream<NetworkState> watchNetwork() async* {
    yield _network;
    yield* _networks.stream;
  }

  @override
  Future<SyncResult> syncNow(SyncTrigger trigger) async {
    triggers.add(trigger);
    if (_network.isOnline && isServerReachable && (_queue.isAutomatic || trigger == SyncTrigger.manual)) {
      hold([
        for (final entry in _queue.entries)
          if (!entry.isInQueue) entry,
      ]);
    }
    return result;
  }

  @override
  Future<SyncResult> sendPhotoNow(String localId) async {
    sentPhotos.add(localId);
    return result;
  }

  @override
  Future<DeliveryState> sendSoon(String localId) async {
    delivered.add(localId);
    return delivery;
  }

  @override
  Future<void> setAutomatic({required bool isAutomatic}) async =>
      hold(_queue.entries, isAutomatic: isAutomatic);

  @override
  Future<void> setPhotosNeedWifi({required bool isNeeded}) async =>
      queue = overview(_queue.entries, isAutomatic: _queue.isAutomatic, doPhotosNeedWifi: isNeeded);

  @override
  Future<void> prepare() async => preparations++;

  @override
  Future<void> stop() async => stops++;

  @override
  Future<void> requestReminderPermission() async => permissionRequests++;
}

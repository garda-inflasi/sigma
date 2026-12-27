import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../domain/models/network_state.dart';
import '../../../domain/models/price_entry.dart';
import '../../../domain/models/sync_overview.dart';
import '../../services/device/background_sync_service.dart';
import '../../services/device/connectivity_service.dart';
import '../../services/device/reminder_service.dart';
import '../../services/sdk/generated/api/sdk.dart';
import '../../services/sdk/sdk_converters.dart';
import '../../services/sdk/sdk_service.dart';
import '../auth/auth_repository.dart';
import 'network_monitor.dart';

abstract interface class SyncRepository {
  /// The queue now and after every change, at most four times a second.
  Stream<SyncOverview> watchQueue();

  Stream<NetworkState> watchNetwork();

  /// There is never more than one round at a time. A round that was interrupted is tried again on its own.
  Future<SyncResult> syncNow(SyncTrigger trigger);

  /// Sends the photo of one entry now: also over mobile data, and also when it was refused before.
  Future<SyncResult> sendPhotoNow(String localId);

  /// Starts sending and waits a moment for the answer to one price.
  Future<DeliveryState> sendSoon(String localId);

  Future<void> setAutomatic({required bool isAutomatic});

  Future<void> setPhotosNeedWifi({required bool isNeeded});

  /// Lets the system send while the app is closed, and removes photos that belong to no price.
  Future<void> prepare();

  /// After signing out on purpose there is nothing left to be reminded of.
  Future<void> stop();

  Future<void> requestReminderPermission();
}

final syncRepositoryProvider = Provider<SyncRepository>((ref) {
  final repository = SdkSyncRepository(
    () => ref.read(sdkProvider.future),
    const ConnectivityService(),
    const BackgroundSyncService(),
    ReminderService(),
  );
  ref.onDispose(repository.dispose);
  return repository;
});

/// The one source of every number about the queue: pill, badge, banner, sync screen and sign-out sheet.
final syncQueueProvider = StreamProvider<SyncOverview>((ref) {
  final accountId = ref.watch(sessionProvider.select((session) => session.accountId));
  return accountId == null
      ? Stream.value(const SyncOverview())
      : ref.watch(syncRepositoryProvider).watchQueue();
}, retry: (_, _) => null);

final networkStateProvider = StreamProvider<NetworkState>(
  (ref) => ref.watch(syncRepositoryProvider).watchNetwork(),
  retry: (_, _) => null,
);

class SdkSyncRepository implements SyncRepository {
  SdkSyncRepository(this._openSdk, this._connectivity, this._background, this._reminders);

  /// Longer than this and the officer hears "Tersimpan di HP" instead.
  static const _longestAnswer = Duration(seconds: 3);
  static const _reminderDelay = Duration(hours: 12);

  final Future<Sdk> Function() _openSdk;
  final ConnectivityService _connectivity;
  final BackgroundSyncService _background;
  final ReminderService _reminders;
  Timer? _nextRound;
  (DateTime, int)? _reminder;

  void dispose() => _nextRound?.cancel();

  @override
  Stream<SyncOverview> watchQueue() async* {
    final sdk = await _openSdk();
    await for (final overview in sdk.watchSyncQueue()) {
      final converted = overview.toDomain();
      _updateReminder(converted).ignore();
      yield converted;
    }
  }

  @override
  Stream<NetworkState> watchNetwork() => NetworkMonitor(_openSdk, _connectivity).watch();

  @override
  Future<SyncResult> syncNow(SyncTrigger trigger) => _sync(trigger);

  @override
  Future<SyncResult> sendPhotoNow(String localId) => _sync(SyncTrigger.manual, photoOf: localId);

  Future<SyncResult> _sync(SyncTrigger trigger, {String? photoOf}) => guardSdk(() async {
    _nextRound?.cancel();
    final sdk = await _openSdk();
    final isOnWifi = await _connectivity.current() == NetworkState.wifi;
    final summary = await sdk.syncNow(trigger: trigger.toSdk(), isOnWifi: isOnWifi, photoOf: photoOf);
    if (summary.retryAfterMs case final milliseconds?) {
      _nextRound?.cancel();
      _nextRound = Timer(Duration(milliseconds: milliseconds), () => syncNow(SyncTrigger.automatic).ignore());
    }
    return summary.toDomain();
  });

  @override
  Future<DeliveryState> sendSoon(String localId) async {
    final sdk = await _openSdk();
    final answer = sdk
        .watchSyncQueue()
        .map((overview) => _delivery(overview.toDomain(), localId))
        .firstWhere((delivery) => delivery != DeliveryState.waiting, orElse: () => DeliveryState.waiting)
        .timeout(_longestAnswer, onTimeout: () => DeliveryState.waiting);
    syncNow(SyncTrigger.automatic).ignore();
    final delivery = await answer;
    if (delivery == DeliveryState.waiting) _background.runWhenOnline().ignore();
    return delivery;
  }

  @override
  Future<void> setAutomatic({required bool isAutomatic}) => guardSdk(() async {
    await (await _openSdk()).setAutomaticSync(isAutomatic: isAutomatic);
    await (isAutomatic ? _background.register() : _background.cancel());
  });

  @override
  Future<void> setPhotosNeedWifi({required bool isNeeded}) =>
      guardSdk(() async => (await _openSdk()).setPhotosNeedWifi(isNeeded: isNeeded));

  @override
  Future<void> prepare() => guardSdk(() async {
    final sdk = await _openSdk();
    await sdk.cleanUpPhotos();
    if ((await sdk.syncOverview()).isAutomatic) await _background.register();
  });

  @override
  Future<void> stop() async {
    _nextRound?.cancel();
    _reminder = null;
    await _background.cancel();
    await _reminders.cancel();
  }

  @override
  Future<void> requestReminderPermission() => guardSdk(() async {
    await _reminders.requestPermission();
    // iOS refuses to schedule before it is allowed, so what waits already is scheduled now.
    _reminder = null;
    await _updateReminder((await (await _openSdk()).syncOverview()).toDomain());
  });

  static DeliveryState _delivery(SyncOverview overview, String localId) {
    final entry = overview.entries.where((entry) => entry.localId == localId).firstOrNull;
    return switch (entry?.state) {
      EntryState.done || EntryState.photoPending => DeliveryState.accepted,
      EntryState.conflict => DeliveryState.conflict,
      EntryState.rejected => DeliveryState.rejected,
      EntryState.pending || EntryState.sending || null => DeliveryState.waiting,
    };
  }

  /// Rewritten with every change, so the number in it is right when it appears.
  Future<void> _updateReminder(SyncOverview overview) async {
    final waiting = overview.entries.where((entry) => entry.isInQueue && entry.state != EntryState.rejected);
    final reminder = waiting.isEmpty
        ? null
        : (waiting.first.recordedAt.add(_reminderDelay), overview.unsentCount);
    if (reminder == _reminder) return;
    _reminder = reminder;
    if (reminder == null) return _reminders.cancel();
    final (time, count) = reminder;
    if (time.isBefore(DateTime.now())) return;
    await _reminders.schedule(time, '$count harga belum terkirim. Buka aplikasi saat ada sinyal.');
  }
}

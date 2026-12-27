import 'dart:io';
import 'dart:ui';

import 'package:flutter/widgets.dart';
import 'package:workmanager/workmanager.dart';

import '../../../domain/models/network_state.dart';
import '../sdk/generated/api/sync.dart' as sdk;
import '../sdk/sdk_service.dart';
import 'connectivity_service.dart';

/// Lets WorkManager and BGTaskScheduler send the queue while the app is closed.
class BackgroundSyncService {
  const BackgroundSyncService();

  /// Also listed in `Info.plist`.
  static const _periodicTask = 'id.gardainflasi.lapangan.sync';
  static const _whenOnlineTask = 'id.gardainflasi.lapangan.sync-when-online';
  static final _needsNetwork = Constraints(networkType: NetworkType.connected);

  Future<void> register() async {
    await Workmanager().initialize(runBackgroundSync);
    await Workmanager().registerPeriodicTask(
      _periodicTask,
      _periodicTask,
      constraints: _needsNetwork,
      existingWorkPolicy: ExistingPeriodicWorkPolicy.keep,
    );
  }

  /// Sends as soon as there is a signal. iOS has no such trigger; there the periodic task has to do.
  Future<void> runWhenOnline() async {
    if (!Platform.isAndroid) return;
    await Workmanager().registerOneOffTask(
      _whenOnlineTask,
      _whenOnlineTask,
      constraints: _needsNetwork,
      existingWorkPolicy: ExistingWorkPolicy.keep,
    );
  }

  Future<void> cancel() => Workmanager().cancelAll();
}

/// Runs in its own isolate. The SDK makes sure that this and the screens never send at the same time.
@pragma('vm:entry-point')
void runBackgroundSync() {
  WidgetsFlutterBinding.ensureInitialized();
  DartPluginRegistrant.ensureInitialized();
  // iOS allows about 30 seconds, WorkManager 10 minutes.
  final timeLimit = Platform.isIOS ? const Duration(seconds: 20) : const Duration(minutes: 8);
  Workmanager().executeTask((_, _) async {
    try {
      final sdkInstance = await openSdk();
      final summary = await sdkInstance.syncNow(
        trigger: sdk.SyncTrigger.background,
        isOnWifi: await const ConnectivityService().current() == NetworkState.wifi,
        timeLimitMs: timeLimit.inMilliseconds,
      );
      return summary.outcome != sdk.SyncOutcome.interrupted;
    } on Object {
      // Signed out, or no signal after all: WorkManager tries again later.
      return false;
    }
  });
}

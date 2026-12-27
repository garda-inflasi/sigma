import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../data/repositories/sync/sync_repository.dart';
import '../../../domain/models/network_state.dart';
import '../../../domain/models/sync_overview.dart';

/// The queue and the network, as every screen shows them.
class SyncStatus {
  const SyncStatus({required this.queue, required this.network, this.isNetworkKnown = true});

  final SyncOverview queue;
  final NetworkState network;

  /// False for the moment in which the app has only just opened.
  final bool isNetworkKnown;

  bool get isOnline => network.isOnline;

  /// Prices leave without a button.
  bool get sendsOnItsOwn => isOnline && queue.isAutomatic;

  int get sending => queue.isRunning ? queue.total - queue.sent : 0;
}

final syncStatusProvider = Provider<SyncStatus>((ref) {
  final network = ref.watch(networkStateProvider).value;
  return SyncStatus(
    queue: ref.watch(syncQueueProvider).value ?? const SyncOverview(),
    // Nobody is told to be offline before that is known.
    network: network ?? NetworkState.wifi,
    isNetworkKnown: network != null,
  );
});

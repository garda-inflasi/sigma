import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../data/repositories/conflict/conflict_repository.dart';
import '../../../data/repositories/reference_data/reference_data_repository.dart';
import '../../../data/repositories/sync/sync_repository.dart';
import '../../../domain/models/app_failure.dart';
import '../../../domain/models/price_entry.dart';
import '../../../domain/models/sync_overview.dart';

class ConflictState {
  const ConflictState({required this.entry, required this.median, required this.isInMarketArea});

  final PriceEntry entry;
  final int? median;

  /// Null when the price was recorded without a location.
  final bool? isInMarketArea;
}

/// The conflict with this local id, or the oldest one. Null when there is none (any more).
final conflictViewModelProvider = AsyncNotifierProvider.autoDispose
    .family<ConflictViewModel, ConflictState?, String?>(ConflictViewModel.new, retry: (_, _) => null);

class ConflictViewModel extends AsyncNotifier<ConflictState?> {
  ConflictViewModel(this.localId);

  final String? localId;

  @override
  Future<ConflictState?> build() async {
    final conflicts = (await ref.watch(syncQueueProvider.future)).conflicts;
    final entry = conflicts.where((entry) => entry.localId == localId).firstOrNull ?? conflicts.firstOrNull;
    if (entry == null) return null;
    final referenceData = ref.read(referenceDataRepositoryProvider);
    final market = (await referenceData.cached())?.market(entry.marketId);
    final location = entry.location;
    return ConflictState(
      entry: entry,
      median:
          entry.conflict?.median ??
          referenceData.findMedian(entry.marketId, entry.commodityId, entry.priceType)?.median,
      isInMarketArea: location == null || market == null
          ? null
          : referenceData.measureDistance(location.latitude, location.longitude, market).isWithinRadius,
    );
  }

  /// Works offline. Null when it worked, otherwise the reason.
  Future<String?> sendNote(String note) async {
    final entry = state.value?.entry;
    if (entry == null) return null;
    try {
      await ref.read(conflictRepositoryProvider).addNote(entry.localId, note.trim());
    } on AppFailure catch (failure) {
      return failure.message;
    }
    ref.read(syncRepositoryProvider).syncNow(SyncTrigger.automatic).ignore();
    return null;
  }
}

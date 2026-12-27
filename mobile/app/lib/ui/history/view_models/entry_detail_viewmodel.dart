import 'dart:typed_data';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../data/repositories/history/history_repository.dart';
import '../../../data/repositories/price/price_repository.dart';
import '../../../data/repositories/sync/sync_repository.dart';
import '../../../domain/models/app_failure.dart';
import '../../../domain/models/history.dart';
import '../../../domain/models/price_entry.dart';
import '../../core/view_models/sync_status_viewmodel.dart';

typedef PhotoKey = ({String? path, String? serverId, bool isThumbnail});

/// Asked for by a row once it is visible, and by the sheet. Null when there is no photo.
final entryPhotoProvider = FutureProvider.autoDispose.family<Uint8List?, PhotoKey>(
  (ref, key) => ref
      .watch(historyRepositoryProvider)
      .loadPhoto(path: key.path, serverId: key.serverId, isThumbnail: key.isThumbnail),
  retry: (_, _) => null,
);

/// Null when the entry has no photo at all.
PhotoKey? photoKeyOf(HistoryEntry entry, {required bool isThumbnail}) =>
    entry.photoPath == null && !entry.hasServerPhoto
    ? null
    : (
        path: entry.photoPath,
        serverId: entry.hasServerPhoto ? entry.serverId : null,
        isThumbnail: isThumbnail,
      );

final entryDetailViewModelProvider = AsyncNotifierProvider.autoDispose
    .family<EntryDetailViewModel, EntryDetail, EntryKey>(EntryDetailViewModel.new, retry: (_, _) => null);

class EntryDetailViewModel extends AsyncNotifier<EntryDetail> {
  EntryDetailViewModel(this.key);

  final EntryKey key;

  HistoryRepository get _repository => ref.read(historyRepositoryProvider);

  @override
  Future<EntryDetail> build() async {
    ref.listen(syncQueueProvider, (_, _) => _showCached().ignore());
    final known = await _repository.cachedDetail(key);
    if (known == null) return _repository.loadDetail(key);
    // An entry that never left the phone is not known anywhere else.
    if (known.entry.serverId != null) Future.microtask(_refresh);
    return known;
  }

  void retry() => ref.invalidateSelf();

  Future<void> openMap() async {
    final entry = state.value?.entry;
    if (entry == null) return;
    if ((entry.latitude, entry.longitude) case (final latitude?, final longitude?)) {
      await ref.read(priceRepositoryProvider).openMap(latitude, longitude);
    }
  }

  /// Null when the photo has arrived, otherwise what to tell the officer.
  Future<String?> sendPhoto() async {
    final localId = state.value?.entry.localId;
    if (localId == null || !ref.read(syncStatusProvider).isOnline) {
      return 'Butuh sinyal untuk mengunggah foto';
    }
    try {
      final result = await ref.read(syncRepositoryProvider).sendPhotoNow(localId);
      await _showCached();
      if (!ref.mounted || state.value?.entry.photoState == PhotoState.uploaded) return null;
      return result.message ?? 'Foto belum terunggah. Coba lagi sebentar lagi.';
    } on AppFailure catch (failure) {
      return failure.message;
    }
  }

  /// Local id to change this entry with; one that is only on the server is brought to this phone first.
  /// Throws an [AppFailure].
  Future<String> bringToPhone() async {
    final entry = state.requireValue.entry;
    final isHere = ref.read(syncStatusProvider).queue.entries.any((known) => known.localId == entry.localId);
    if (isHere || entry.serverId == null) return entry.localId!;
    return (await ref.read(priceRepositoryProvider).openServerEntry(entry.serverId!)).localId;
  }

  Future<void> _refresh() async {
    try {
      final detail = await _repository.loadDetail(key);
      if (ref.mounted) state = AsyncData(detail);
    } on AppFailure {
      // What this phone knows stays.
    }
  }

  Future<void> _showCached() async {
    try {
      final detail = await _repository.cachedDetail(key);
      if (ref.mounted && detail != null && state.hasValue) state = AsyncData(detail);
    } on AppFailure {
      // The same.
    }
  }
}

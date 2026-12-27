import 'dart:async';
import 'dart:typed_data';

import 'package:garda_lapangan/data/repositories/history/history_repository.dart';
import 'package:garda_lapangan/domain/models/app_failure.dart';
import 'package:garda_lapangan/domain/models/history.dart';
import 'package:garda_lapangan/domain/models/price_entry.dart';

import '../models/sample_data.dart';

class FakeHistoryRepository implements HistoryRepository {
  List<HistoryEntry> entries = SampleData.history();

  /// Pages the server still has.
  final pages = <List<HistoryEntry>>[];
  DateTime? serverTime = SampleData.today(8, 10);
  AppFailure? failure;

  /// Holds the next page open.
  Completer<void>? isLoading;
  int loads = 0;
  int moreLoads = 0;
  final details = <EntryKey, EntryDetail>{};
  final loadedPhotos = <String>[];
  Uint8List? photo;

  History _list(HistoryFilter filter) => History(
    entries: filter == HistoryFilter.all
        ? entries
        : [
            for (final entry in entries)
              if (entry.serverStatus == ServerStatus.rejected) entry,
          ],
    hasMore: pages.isNotEmpty,
    serverTime: serverTime,
  );

  void _check() {
    if (failure case final failure?) throw failure;
  }

  @override
  Future<History> cached(HistoryFilter filter) async => _list(filter);

  @override
  Future<History> load(HistoryFilter filter) async {
    loads++;
    _check();
    return _list(filter);
  }

  @override
  Future<History> loadMore(HistoryFilter filter) async {
    moreLoads++;
    await isLoading?.future;
    _check();
    entries = [...entries, ...pages.removeAt(0)];
    return _list(filter);
  }

  @override
  Future<EntryDetail?> cachedDetail(EntryKey key) async {
    if (details[key] case final detail?) return detail;
    final entry = entries.where((entry) => entry.key == key).firstOrNull;
    return entry == null ? null : EntryDetail(entry: entry, unit: 'kg', accuracyMeters: 9, isInArea: true);
  }

  @override
  Future<EntryDetail> loadDetail(EntryKey key) async {
    _check();
    return await cachedDetail(key) ??
        (throw const AppFailure('Data tidak ditemukan atau sudah dihapus.', code: 'TIDAK_DITEMUKAN'));
  }

  @override
  Future<Uint8List?> loadPhoto({String? path, String? serverId, required bool isThumbnail}) async {
    loadedPhotos.add('${path ?? serverId}${isThumbnail ? ' small' : ''}');
    return photo;
  }
}

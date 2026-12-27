import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../domain/models/history.dart';
import '../../services/sdk/generated/api/sdk.dart';
import '../../services/sdk/sdk_converters.dart';
import '../../services/sdk/sdk_service.dart';

/// Every price of the officer: those on this phone together with the pages of the server.
abstract interface class HistoryRepository {
  /// What this phone knows, without asking the server.
  Future<History> cached(HistoryFilter filter);

  /// Loads the newest page again; older pages stay. Falls back to the cache without a signal.
  Future<History> load(HistoryFilter filter);

  /// Adds the page after those already loaded.
  Future<History> loadMore(HistoryFilter filter);

  /// Null when this phone never saw the entry.
  Future<EntryDetail?> cachedDetail(EntryKey key);

  Future<EntryDetail> loadDetail(EntryKey key);

  /// The photo that waits on this phone at [path], otherwise the one on the server. Null when there is none.
  Future<Uint8List?> loadPhoto({String? path, String? serverId, required bool isThumbnail});
}

final historyRepositoryProvider = Provider<HistoryRepository>(
  (ref) => SdkHistoryRepository(() => ref.read(sdkProvider.future)),
);

class SdkHistoryRepository implements HistoryRepository {
  const SdkHistoryRepository(this._openSdk);

  final Future<Sdk> Function() _openSdk;

  @override
  Future<History> cached(HistoryFilter filter) =>
      guardSdk(() async => (await (await _openSdk()).cachedHistory(filter: filter.toSdk())).toDomain());

  @override
  Future<History> load(HistoryFilter filter) =>
      guardSdk(() async => (await (await _openSdk()).loadHistory(filter: filter.toSdk())).toDomain());

  @override
  Future<History> loadMore(HistoryFilter filter) =>
      guardSdk(() async => (await (await _openSdk()).loadMoreHistory(filter: filter.toSdk())).toDomain());

  @override
  Future<EntryDetail?> cachedDetail(EntryKey key) => guardSdk(() async {
    final sdk = await _openSdk();
    return (await sdk.cachedEntryDetail(localId: key.localId, serverId: key.serverId))?.toDomain();
  });

  @override
  Future<EntryDetail> loadDetail(EntryKey key) => guardSdk(() async {
    final sdk = await _openSdk();
    return (await sdk.loadEntryDetail(localId: key.localId, serverId: key.serverId)).toDomain();
  });

  @override
  Future<Uint8List?> loadPhoto({String? path, String? serverId, required bool isThumbnail}) =>
      guardSdk(() async {
        if (path != null) {
          try {
            return await File(path).readAsBytes();
          } on FileSystemException {
            // It was sent in the meantime; the server has it now.
          }
        }
        if (serverId == null) return null;
        return (await _openSdk()).loadPhoto(serverId: serverId, isThumbnail: isThumbnail);
      });
}

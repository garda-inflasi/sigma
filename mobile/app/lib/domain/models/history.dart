import 'location.dart';
import 'price_entry.dart';

enum HistoryFilter {
  all,

  /// Refused by the validator.
  rejected,
}

/// Finds one entry. The local id is preferred; an entry from elsewhere only has the other.
typedef EntryKey = ({String? localId, String? serverId});

/// One price the officer recorded, on this phone, on the server, or both.
class HistoryEntry {
  const HistoryEntry({
    this.localId,
    this.serverId,
    required this.marketId,
    required this.marketName,
    required this.commodityId,
    required this.commodityName,
    this.priceType = PriceType.retail,
    required this.price,
    required this.recordedAt,
    this.latitude,
    this.longitude,
    this.state = EntryState.done,
    this.photoState = PhotoState.none,
    this.serverStatus,
    this.photoPath,
    this.hasServerPhoto = false,
    this.rejectionReason,
    this.isUnsent = false,
  });

  final String? localId;
  final String? serverId;
  final String marketId;
  final String marketName;
  final String commodityId;
  final String commodityName;
  final PriceType priceType;
  final int price;
  final DateTime recordedAt;
  final double? latitude;
  final double? longitude;
  final EntryState state;
  final PhotoState photoState;
  final ServerStatus? serverStatus;

  /// Of the photo that still waits on this phone.
  final String? photoPath;
  final bool hasServerPhoto;
  final String? rejectionReason;

  /// Its price or photo is only on this phone.
  final bool isUnsent;

  EntryKey get key => (localId: localId, serverId: serverId);

  /// Refused by the server or by the validator.
  bool get isRejected => state == EntryState.rejected || serverStatus == ServerStatus.rejected;

  bool get isConflict => state == EntryState.conflict || serverStatus == ServerStatus.conflict;
}

class History {
  const History({this.entries = const [], this.hasMore = false, this.serverTime});

  /// Newest first.
  final List<HistoryEntry> entries;
  final bool hasMore;

  /// When the server gave this list; null when it was never loaded.
  final DateTime? serverTime;
}

class PriceChange {
  const PriceChange(this.price, this.changedAt);

  final int price;
  final DateTime changedAt;
}

class EntryDetail {
  const EntryDetail({
    required this.entry,
    this.unit,
    this.accuracyMeters,
    this.locationSource,
    this.isInArea,
    this.receivedAt,
    this.decidedAt,
    this.priceChanges = const [],
  });

  final HistoryEntry entry;
  final String? unit;
  final double? accuracyMeters;
  final LocationSource? locationSource;

  /// Null without a location, or for a market this phone does not know.
  final bool? isInArea;

  /// By the server.
  final DateTime? receivedAt;

  /// When it got the status it has now.
  final DateTime? decidedAt;
  final List<PriceChange> priceChanges;
}

/// Asks Riwayat to open on the refused prices, e.g. from a notification. Handled once per object.
class OpenRejectedRequest {
  OpenRejectedRequest();
}

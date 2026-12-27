import 'location.dart';

enum PriceType { retail, producer }

/// Where an entry stands on its way to the server.
enum EntryState { pending, sending, photoPending, done, conflict, rejected }

enum PhotoState { none, local, waitingForWifi, failed, uploaded }

/// What the validator decided so far.
enum ServerStatus { draft, submitted, validated, published, rejected, conflict }

/// Another officer recorded a different price for the same thing. Their name is not known here.
class PriceConflict {
  const PriceConflict({this.otherPrice, this.otherRecordedAt, this.median, this.acceptsNote = true});

  final int? otherPrice;
  final DateTime? otherRecordedAt;
  final int? median;

  /// False when only the price can be changed.
  final bool acceptsNote;
}

/// A price on this phone: waiting, on its way, or already accepted.
class PriceEntry {
  const PriceEntry({
    required this.localId,
    this.serverId,
    required this.marketId,
    required this.marketName,
    required this.commodityId,
    required this.commodityName,
    required this.unit,
    this.priceType = PriceType.retail,
    required this.price,
    required this.recordedAt,
    this.location,
    this.taskId,
    this.state = EntryState.pending,
    this.photoState = PhotoState.none,
    this.serverStatus,
    this.conflict,
    this.problem,
  });

  final String localId;
  final String? serverId;
  final String marketId;
  final String marketName;
  final String commodityId;
  final String commodityName;
  final String unit;
  final PriceType priceType;
  final int price;
  final DateTime recordedAt;
  final RecordedLocation? location;
  final String? taskId;
  final EntryState state;
  final PhotoState photoState;
  final ServerStatus? serverStatus;
  final PriceConflict? conflict;

  /// Why something was not accepted, ready to show.
  final String? problem;

  bool get isInQueue =>
      state == EntryState.pending ||
      state == EntryState.sending ||
      state == EntryState.photoPending ||
      state == EntryState.rejected;
}

/// What the officer entered.
class NewPrice {
  const NewPrice({
    required this.marketId,
    required this.commodityId,
    required this.priceType,
    required this.price,
    this.location,
    this.taskId,
    this.photoPath,
    this.replaces,
  });

  final String marketId;
  final String commodityId;
  final PriceType priceType;
  final int price;

  /// Null without GPS: a made-up point would falsify the proof.
  final RecordedLocation? location;
  final String? taskId;
  final String? photoPath;

  /// Local id of the entry to change.
  final String? replaces;
}

class SavedPrice {
  const SavedPrice(this.entry, {this.isClockAhead = false});

  final PriceEntry entry;

  /// The clock of the phone is so far ahead that the server will refuse the price.
  final bool isClockAhead;
}

/// Asks Input to open on one commodity. Every request is a new object, so the same one can be asked twice.
class PriceEntryRequest {
  PriceEntryRequest({
    this.taskId,
    required this.marketId,
    required this.commodityId,
    this.priceType = PriceType.retail,
    this.replaces,
    this.price,
  });

  /// Null uses the open task that asks for this commodity, if there is one.
  final String? taskId;
  final String marketId;
  final String commodityId;
  final PriceType priceType;

  /// Local id of the entry to change.
  final String? replaces;

  /// Already filled in, e.g. that of a refused entry.
  final int? price;
}

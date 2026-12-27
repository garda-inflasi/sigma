import 'dart:async';

import 'package:garda_lapangan/data/repositories/price/price_repository.dart';
import 'package:garda_lapangan/domain/models/app_failure.dart';
import 'package:garda_lapangan/domain/models/evidence_photo.dart';
import 'package:garda_lapangan/domain/models/location.dart';
import 'package:garda_lapangan/domain/models/price_entry.dart';

import '../models/sample_data.dart';

class FakePriceRepository implements PriceRepository {
  FakePriceRepository(this._onSaved);

  final void Function(PriceEntry entry) _onSaved;

  final saved = <NewPrice>[];

  /// Thrown by every save until it is taken away.
  AppFailure? failure;

  /// Holds a save open, to tap again meanwhile.
  Completer<void>? isWriting;
  bool isClockAhead = false;

  RecordedLocation? location = SampleData.location();
  LocationProblem problem = LocationProblem.unavailable;
  final locationRequests = <bool>[];

  EvidencePhoto photo = const EvidencePhoto(
    path: 'assets/fonts/none.jpg',
    sizeBytes: 60000,
    originalSizeBytes: 3100000,
  );
  PhotoProblem? photoProblem;
  final origins = <PhotoOrigin>[];
  final deletedPhotos = <String>[];
  final openedMaps = <(double, double)>[];
  final openedServerEntries = <String>[];
  int openedSettings = 0;

  @override
  Future<SavedPrice> save(NewPrice price) async {
    await isWriting?.future;
    if (failure case final failure?) throw failure;
    saved.add(price);
    final entry = SampleData.entry(
      price.commodityId,
      price.price,
      localId: price.replaces ?? 'local-${saved.length}',
      recordedAt: SampleData.today(9, 30),
    );
    _onSaved(entry);
    return SavedPrice(entry, isClockAhead: isClockAhead);
  }

  @override
  Future<PriceEntry> openServerEntry(String serverId) async {
    openedServerEntries.add(serverId);
    return SampleData.entry('BRS-MED', 13500, localId: 'from-$serverId', state: EntryState.done);
  }

  @override
  Future<RecordedLocation> findLocation({required bool mayAsk}) async {
    locationRequests.add(mayAsk);
    return location ?? (throw LocationException(problem));
  }

  @override
  Future<void> openMap(double latitude, double longitude) async => openedMaps.add((latitude, longitude));

  @override
  Future<void> openSettings() async => openedSettings++;

  @override
  Future<String?> pickPhoto(PhotoOrigin origin) async {
    origins.add(origin);
    if (photoProblem case final problem?) throw PhotoException(problem);
    return 'original';
  }

  @override
  Future<EvidencePhoto> compressPhoto(String path) async => photo;

  @override
  Future<void> deletePhoto(EvidencePhoto photo) async => deletedPhotos.add(photo.path);
}

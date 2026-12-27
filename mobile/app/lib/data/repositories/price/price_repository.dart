import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../domain/models/evidence_photo.dart';
import '../../../domain/models/location.dart';
import '../../../domain/models/price_entry.dart';
import '../../services/device/link_service.dart';
import '../../services/device/location_service.dart';
import '../../services/device/photo_service.dart';
import '../../services/sdk/generated/api/sdk.dart';
import '../../services/sdk/sdk_converters.dart';
import '../../services/sdk/sdk_service.dart';

/// Records prices with their proof: where, and what the label said.
abstract interface class PriceRepository {
  /// Writes to the phone and never waits for the network. The photo is copied, so the temporary one is gone afterwards.
  Future<SavedPrice> save(NewPrice price);

  /// Brings an entry that is only on the server to this phone, so it can be changed. Needs a signal.
  Future<PriceEntry> openServerEntry(String serverId);

  /// Throws a [LocationException]. Shows the question of the system only with [mayAsk].
  Future<RecordedLocation> findLocation({required bool mayAsk});

  Future<void> openMap(RecordedLocation location);

  Future<void> openSettings();

  /// Null when nothing was chosen. Throws a [PhotoException].
  Future<String?> pickPhoto(PhotoOrigin origin);

  /// Throws a [PhotoException].
  Future<EvidencePhoto> compressPhoto(String path);

  Future<void> deletePhoto(EvidencePhoto photo);
}

final priceRepositoryProvider = Provider<PriceRepository>(
  (ref) => SdkPriceRepository(
    () => ref.read(sdkProvider.future),
    const LocationService(),
    const PhotoService(),
    const LinkService(),
  ),
);

class SdkPriceRepository implements PriceRepository {
  const SdkPriceRepository(this._openSdk, this._locations, this._photos, this._links);

  final Future<Sdk> Function() _openSdk;
  final LocationService _locations;
  final PhotoService _photos;
  final LinkService _links;

  @override
  Future<SavedPrice> save(NewPrice price) => guardSdk(() async {
    final saved = await (await _openSdk()).savePrice(entry: price.toSdk());
    if (price.photoPath case final path?) await _photos.delete(path);
    return SavedPrice(saved.entry.toDomain(), isClockAhead: saved.isClockAhead);
  });

  @override
  Future<PriceEntry> openServerEntry(String serverId) =>
      guardSdk(() async => (await (await _openSdk()).openServerEntry(serverId: serverId)).toDomain());

  @override
  Future<RecordedLocation> findLocation({required bool mayAsk}) => _locations.find(mayAsk: mayAsk);

  @override
  Future<void> openMap(RecordedLocation location) => _links.open(
    'https://www.google.com/maps/search/?api=1&query=${location.latitude},${location.longitude}',
  );

  @override
  Future<void> openSettings() => _locations.openSettings();

  @override
  Future<String?> pickPhoto(PhotoOrigin origin) => _photos.pick(origin);

  @override
  Future<EvidencePhoto> compressPhoto(String path) => _photos.compress(path);

  @override
  Future<void> deletePhoto(EvidencePhoto photo) => _photos.delete(photo.path);
}

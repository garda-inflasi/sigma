import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../domain/models/price_entry.dart';
import '../../../domain/models/reference_data.dart';
import '../../services/sdk/generated/api/reference_data.dart' as sdk;
import '../../services/sdk/generated/api/sdk.dart';
import '../../services/sdk/sdk_converters.dart';
import '../../services/sdk/sdk_service.dart';

/// Markets, commodities and medians.
abstract interface class ReferenceDataRepository {
  /// Works offline. Null before the first download.
  Future<ReferenceData?> cached();

  /// Asks the server at most once every 15 minutes, and keeps the old data without a signal.
  Future<ReferenceData> load();

  /// Fast enough for every key press.
  MedianReference? findMedian(String marketId, String commodityId, PriceType priceType);

  PriceDeviation? compareWithMedian(int price, int median);

  /// From the centre of the market, by the same rule as the server.
  MarketDistance measureDistance(double latitude, double longitude, Market market);
}

final referenceDataRepositoryProvider = Provider<ReferenceDataRepository>(
  (ref) => SdkReferenceDataRepository(() => ref.read(sdkProvider.future)),
);

class SdkReferenceDataRepository implements ReferenceDataRepository {
  SdkReferenceDataRepository(this._openSdk);

  final Future<Sdk> Function() _openSdk;
  Sdk? _sdk;

  @override
  Future<ReferenceData?> cached() => guardSdk(() async {
    final sdk = _sdk = await _openSdk();
    return (await sdk.cachedReferenceData())?.toDomain();
  });

  @override
  Future<ReferenceData> load() => guardSdk(() async {
    final sdk = _sdk = await _openSdk();
    return (await sdk.loadReferenceData()).toDomain();
  });

  @override
  MedianReference? findMedian(String marketId, String commodityId, PriceType priceType) {
    final found = _sdk?.findMedian(
      marketId: marketId,
      commodityId: commodityId,
      priceType: priceType.toSdk(),
    );
    return found == null ? null : MedianReference(found.median, isRegency: found.isRegency);
  }

  @override
  PriceDeviation? compareWithMedian(int price, int median) {
    final deviation = sdk.compareWithMedian(price: price, median: median);
    if (deviation == null) return null;
    final level = switch (deviation.level) {
      sdk.DeviationLevel.sharpDrop => DeviationLevel.sharpDrop,
      sdk.DeviationLevel.drop => DeviationLevel.drop,
      sdk.DeviationLevel.stable => DeviationLevel.stable,
      sdk.DeviationLevel.rise => DeviationLevel.rise,
      sdk.DeviationLevel.sharpRise => DeviationLevel.sharpRise,
      sdk.DeviationLevel.extremeRise => DeviationLevel.extremeRise,
    };
    return PriceDeviation(deviation.percent, level, isFar: deviation.isFar);
  }

  @override
  MarketDistance measureDistance(double latitude, double longitude, Market market) {
    final distance = sdk.measureDistance(
      latitude: latitude,
      longitude: longitude,
      marketLatitude: market.latitude,
      marketLongitude: market.longitude,
      radiusMeters: market.radiusMeters,
    );
    return MarketDistance(distance.meters, isWithinRadius: distance.isWithinRadius);
  }
}

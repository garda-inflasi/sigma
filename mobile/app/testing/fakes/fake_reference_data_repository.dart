import 'dart:math';

import 'package:garda_lapangan/data/repositories/reference_data/reference_data_repository.dart';
import 'package:garda_lapangan/domain/models/app_failure.dart';
import 'package:garda_lapangan/domain/models/price_entry.dart';
import 'package:garda_lapangan/domain/models/reference_data.dart';

import '../models/sample_data.dart';

/// Simple sums in place of the SDK, whose own tests cover the rules.
class FakeReferenceDataRepository implements ReferenceDataRepository {
  ReferenceData? stored = SampleData.referenceData;
  AppFailure? failure;
  int loads = 0;
  bool isRegencyMedian = false;

  @override
  Future<ReferenceData?> cached() async => stored;

  @override
  Future<ReferenceData> load() async {
    loads++;
    if (failure case final failure?) throw failure;
    return stored = SampleData.referenceData;
  }

  @override
  MedianReference? findMedian(String marketId, String commodityId, PriceType priceType) =>
      switch (SampleData.medians[commodityId]) {
        final median? => MedianReference(median, isRegency: isRegencyMedian),
        null => null,
      };

  @override
  PriceDeviation? compareWithMedian(int price, int median) {
    final percent = (price - median) * 100 / median;
    final level = switch (percent) {
      <= -8 => DeviationLevel.sharpDrop,
      <= -3 => DeviationLevel.drop,
      <= 3 => DeviationLevel.stable,
      <= 7 => DeviationLevel.rise,
      <= 12 => DeviationLevel.sharpRise,
      _ => DeviationLevel.extremeRise,
    };
    return PriceDeviation(percent, level, isFar: percent.abs() > 7);
  }

  @override
  MarketDistance measureDistance(double latitude, double longitude, Market market) {
    final north = (latitude - market.latitude) * 111195;
    final east = (longitude - market.longitude) * 111195 * cos(market.latitude * pi / 180);
    final meters = sqrt(north * north + east * east);
    return MarketDistance(meters, isWithinRadius: meters <= market.radiusMeters);
  }
}

class Market {
  const Market({
    required this.id,
    required this.name,
    required this.regencyCode,
    required this.latitude,
    required this.longitude,
    required this.radiusMeters,
  });

  final String id;
  final String name;
  final String regencyCode;
  final double latitude;
  final double longitude;
  final int radiusMeters;
}

class Commodity {
  const Commodity({required this.id, required this.name, required this.unit});

  final String id;
  final String name;
  final String unit;
}

class ReferenceData {
  const ReferenceData({required this.markets, required this.commodities});

  final List<Market> markets;

  /// Only the active ones.
  final List<Commodity> commodities;

  Market? market(String? id) => markets.where((market) => market.id == id).firstOrNull;

  Commodity? commodity(String? id) => commodities.where((commodity) => commodity.id == id).firstOrNull;
}

/// What a price is compared with.
class MedianReference {
  const MedianReference(this.median, {this.isRegency = false});

  final int median;

  /// Too few prices in the market itself, so this is the median of its regency.
  final bool isRegency;
}

enum DeviationLevel { sharpDrop, drop, stable, rise, sharpRise, extremeRise }

class PriceDeviation {
  const PriceDeviation(this.percent, this.level, {this.isFar = false});

  final double percent;
  final DeviationLevel level;

  /// Deserves a second look before it is sent.
  final bool isFar;
}

/// A preview; the server decides.
class MarketDistance {
  const MarketDistance(this.meters, {required this.isWithinRadius});

  final double meters;
  final bool isWithinRadius;
}

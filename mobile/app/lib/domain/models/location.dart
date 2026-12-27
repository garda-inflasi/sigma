enum LocationSource {
  gps,
  network,

  /// Reported by the system as a mock location.
  simulated,
}

/// Where the phone was while a price was recorded.
class RecordedLocation {
  const RecordedLocation({
    required this.latitude,
    required this.longitude,
    required this.accuracyMeters,
    required this.source,
    required this.foundAt,
  });

  final double latitude;
  final double longitude;
  final double accuracyMeters;
  final LocationSource source;
  final DateTime foundAt;
}

enum LocationProblem {
  /// Never asked, so the reason comes first.
  notAsked,
  denied,

  /// Only the settings of the phone can change it.
  deniedForever,

  /// No GPS point, or GPS is switched off.
  unavailable,
}

class LocationException implements Exception {
  const LocationException(this.problem);

  final LocationProblem problem;
}

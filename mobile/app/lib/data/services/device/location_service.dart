import 'dart:async';

import 'package:geolocator/geolocator.dart';

import '../../../domain/models/location.dart';

class LocationService {
  const LocationService();

  /// An officer waits no longer than this for a point.
  static const _longestSearch = Duration(seconds: 15);

  /// Key of the explanation in `Info.plist`.
  static const _accuracyPurpose = 'PriceLocation';

  /// Throws a [LocationException]. Asks for permission only with [mayAsk].
  Future<RecordedLocation> find({required bool mayAsk}) async {
    await _checkPermission(mayAsk: mayAsk);
    if (!await Geolocator.isLocationServiceEnabled()) {
      throw const LocationException(LocationProblem.unavailable);
    }
    var accuracy = await Geolocator.getLocationAccuracy();
    if (accuracy == LocationAccuracyStatus.reduced && mayAsk) {
      accuracy = await Geolocator.requestTemporaryFullAccuracy(
        purposeKey: _accuracyPurpose,
      ).catchError((_) => LocationAccuracyStatus.reduced);
    }
    try {
      final position = await Geolocator.getCurrentPosition(
        locationSettings: const LocationSettings(timeLimit: _longestSearch),
      );
      return RecordedLocation(
        latitude: position.latitude,
        longitude: position.longitude,
        accuracyMeters: position.accuracy,
        source: position.isMocked
            ? LocationSource.simulated
            : accuracy == LocationAccuracyStatus.reduced
            ? LocationSource.network
            : LocationSource.gps,
        foundAt: DateTime.now(),
      );
    } on Exception {
      throw const LocationException(LocationProblem.unavailable);
    }
  }

  Future<void> openSettings() => Geolocator.openAppSettings();

  Future<void> _checkPermission({required bool mayAsk}) async {
    var permission = await Geolocator.checkPermission();
    if (permission == LocationPermission.denied && mayAsk) {
      permission = await Geolocator.requestPermission();
      if (permission == LocationPermission.denied) throw const LocationException(LocationProblem.denied);
    }
    switch (permission) {
      case LocationPermission.denied || LocationPermission.unableToDetermine:
        throw const LocationException(LocationProblem.notAsked);
      case LocationPermission.deniedForever:
        throw const LocationException(LocationProblem.deniedForever);
      case LocationPermission.whileInUse || LocationPermission.always:
        break;
    }
  }
}

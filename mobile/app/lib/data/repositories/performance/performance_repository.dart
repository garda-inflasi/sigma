import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../domain/models/performance.dart';
import '../../services/sdk/generated/api/sdk.dart';
import '../../services/sdk/sdk_converters.dart';
import '../../services/sdk/sdk_service.dart';

abstract interface class PerformanceRepository {
  /// Null when it was never loaded.
  Future<Performance?> cached();

  /// Falls back to the cache without a signal.
  Future<Performance> load();
}

final performanceRepositoryProvider = Provider<PerformanceRepository>(
  (ref) => SdkPerformanceRepository(() => ref.read(sdkProvider.future)),
);

class SdkPerformanceRepository implements PerformanceRepository {
  const SdkPerformanceRepository(this._openSdk);

  final Future<Sdk> Function() _openSdk;

  @override
  Future<Performance?> cached() =>
      guardSdk(() async => (await (await _openSdk()).cachedPerformance())?.toDomain());

  @override
  Future<Performance> load() => guardSdk(() async => (await (await _openSdk()).loadPerformance()).toDomain());
}

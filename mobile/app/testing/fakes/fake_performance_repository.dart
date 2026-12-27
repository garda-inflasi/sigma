import 'package:garda_lapangan/data/repositories/performance/performance_repository.dart';
import 'package:garda_lapangan/domain/models/app_failure.dart';
import 'package:garda_lapangan/domain/models/performance.dart';

import '../models/sample_data.dart';

class FakePerformanceRepository implements PerformanceRepository {
  Performance? stored = SampleData.performance;
  AppFailure? failure;

  @override
  Future<Performance?> cached() async => stored;

  @override
  Future<Performance> load() async => failure == null ? stored! : throw failure!;
}

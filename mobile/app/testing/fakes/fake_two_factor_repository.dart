import 'package:garda_lapangan/data/repositories/security/two_factor_repository.dart';
import 'package:garda_lapangan/domain/models/app_failure.dart';

class FakeTwoFactorRepository implements TwoFactorRepository {
  AppFailure? failure;
  final calls = <String>[];

  void _call(String call) {
    if (failure case final failure?) throw failure;
    calls.add(call);
  }

  @override
  Future<void> disable(String password) async => _call('disable $password');

  @override
  Future<List<String>> createBackupCodes(String password) async {
    _call('codes $password');
    return const [
      '7K2M-9QXT', '4HJD-2WPL', 'R8VN-3FKE', 'T5CB-7YMA', 'X9GP-6DQS', //
      'L3WZ-8HRU', 'N6FT-4JVK', 'P2XE-5CBG', 'Q7MA-9LDW', 'S4YH-3TNZ',
    ];
  }
}

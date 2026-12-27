import 'package:garda_lapangan/data/repositories/profile/profile_repository.dart';
import 'package:garda_lapangan/domain/models/app_failure.dart';
import 'package:garda_lapangan/domain/models/officer_profile.dart';

import '../models/sample_data.dart';

class FakeProfileRepository implements ProfileRepository {
  OfficerProfile current = SampleData.profile;
  AppFailure? failure;
  final updates = <(String, String)>[];

  @override
  Future<OfficerProfile?> cached() async => current;

  @override
  Future<OfficerProfile> load() async => failure == null ? current : throw failure!;

  @override
  Future<OfficerProfile> update({required String name, required String phone}) async {
    if (failure case final failure?) throw failure;
    updates.add((name, phone));
    return current = OfficerProfile(
      name: name,
      email: current.email,
      phone: phone,
      role: current.role,
      regencyName: current.regencyName,
    );
  }
}

import 'package:garda_lapangan/data/repositories/app_version/app_version_repository.dart';
import 'package:garda_lapangan/domain/models/app_version.dart';

class FakeAppVersionRepository implements AppVersionRepository {
  FakeAppVersionRepository(this.onCheck);

  Future<AppVersion> Function() onCheck;

  @override
  Future<AppVersion> check() => onCheck();
}

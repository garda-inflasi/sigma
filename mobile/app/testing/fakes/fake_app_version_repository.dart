import 'dart:async';

import 'package:garda_lapangan/data/repositories/app_version/app_version_repository.dart';
import 'package:garda_lapangan/domain/models/app_version.dart';

class FakeAppVersionRepository implements AppVersionRepository {
  FakeAppVersionRepository([this.version = const AppVersion()]);

  AppVersion version;
  Exception? failure;
  final requiredUpdates = StreamController<AppVersion>.broadcast();
  final postponed = <String>[];

  /// Answer kept from an earlier start.
  AppVersion last = const AppVersion();
  final openedStores = <String>[];

  @override
  Future<AppVersion> lastKnown() async => failure == null ? last : throw failure!;

  @override
  Future<void> openStore(String storeUrl) async => openedStores.add(storeUrl);

  @override
  Future<AppVersion> check() async => failure == null ? version : throw failure!;

  @override
  Stream<AppVersion> watchRequiredUpdates() => requiredUpdates.stream;

  @override
  Future<void> postpone(String version) async => postponed.add(version);
}

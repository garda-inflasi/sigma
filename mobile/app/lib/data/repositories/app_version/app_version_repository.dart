import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../domain/models/app_version.dart';
import '../../services/device/link_service.dart';
import '../../services/sdk/generated/api/sdk.dart';
import '../../services/sdk/sdk_service.dart';

abstract interface class AppVersionRepository {
  /// Last answer of the server, without asking it.
  Future<AppVersion> lastKnown();

  /// Uses the last answer while offline.
  Future<AppVersion> check();

  Future<void> openStore(String storeUrl);

  /// Emits when any request was refused because this version is too old.
  Stream<AppVersion> watchRequiredUpdates();

  /// [version] is not offered again.
  Future<void> postpone(String version);
}

final appVersionRepositoryProvider = Provider<AppVersionRepository>(
  (ref) => SdkAppVersionRepository(() => ref.read(sdkProvider.future), const LinkService()),
);

class SdkAppVersionRepository implements AppVersionRepository {
  const SdkAppVersionRepository(this._openSdk, this._links);

  final Future<Sdk> Function() _openSdk;
  final LinkService _links;

  @override
  Future<AppVersion> lastKnown() => guardSdk(() async => _convert((await _openSdk()).lastAppVersionStatus()));

  @override
  Future<void> openStore(String storeUrl) => _links.open(storeUrl);

  @override
  Future<AppVersion> check() => guardSdk(() async => _convert(await (await _openSdk()).checkAppVersion()));

  @override
  Stream<AppVersion> watchRequiredUpdates() async* {
    final sdk = await _openSdk();
    await for (final event in sdk.watchEvents()) {
      if (event is! AppEvent_UpdateRequired) continue;
      // The refusal carries no message or store address; the version check does.
      final status = _convert(await sdk.checkAppVersion());
      yield AppVersion(isUpdateRequired: true, storeUrl: status.storeUrl, message: status.message);
    }
  }

  @override
  Future<void> postpone(String version) =>
      guardSdk(() async => (await _openSdk()).postponeUpdate(version: version));

  AppVersion _convert(AppVersionStatus status) => AppVersion(
    isUpdateRequired: status.isUpdateRequired,
    offeredVersion: status.offeredVersion,
    storeUrl: status.storeUrl,
    message: status.message,
  );
}

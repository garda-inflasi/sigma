import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../domain/models/app_failure.dart';
import '../../../domain/models/app_version.dart';
import '../../services/sdk/generated/api/error.dart';
import '../../services/sdk/generated/api/sdk.dart';
import '../../services/sdk/sdk_service.dart';

abstract interface class AppVersionRepository {
  /// Throws [AppFailure].
  Future<AppVersion> check();
}

final appVersionRepositoryProvider = Provider<AppVersionRepository>(
  (ref) => SdkAppVersionRepository(() => ref.read(sdkProvider.future)),
);

class SdkAppVersionRepository implements AppVersionRepository {
  const SdkAppVersionRepository(this._openSdk);

  final Future<Sdk> Function() _openSdk;

  @override
  Future<AppVersion> check() async {
    try {
      final sdk = await _openSdk();
      final status = await sdk.checkAppVersion();
      return AppVersion(isUpdateRequired: status.isUpdateRequired, storeUrl: status.storeUrl);
    } on SdkException catch (error) {
      throw AppFailure(error.message);
    }
  }
}

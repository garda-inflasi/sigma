import 'dart:io';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart';
import 'package:package_info_plus/package_info_plus.dart';
import 'package:path_provider/path_provider.dart';

import '../../../config/app_config.dart';
import '../../../domain/models/app_failure.dart';
import '../device/device_info_service.dart';
import '../device/token_vault_service.dart';
import 'generated/api/error.dart';
import 'generated/api/sdk.dart';
import 'generated/frb_generated.dart';

/// The SDK, opened once per isolate.
final sdkProvider = FutureProvider<Sdk>((ref) => openSdk(), retry: (_, _) => null);

/// Also used by background tasks, which run in their own isolate without providers.
Future<Sdk> openSdk() async {
  // On iOS the SDK is linked into the app itself.
  await RustLib.init(externalLibrary: Platform.isIOS ? ExternalLibrary.process(iKnowHowToUseIt: true) : null);
  final directory = await getApplicationSupportDirectory();
  final packageInfo = await PackageInfo.fromPlatform();
  const vault = TokenVaultService();
  return Sdk.open(
    baseUrl: AppConfig.apiBaseUrl,
    folder: directory.path,
    appVersion: packageInfo.version,
    deviceName: await const DeviceInfoService().modelName(),
    readVault: vault.read,
    writeVault: vault.write,
  );
}

/// Turns an SDK error into the failure the app works with.
Future<T> guardSdk<T>(Future<T> Function() call) async {
  try {
    return await call();
  } on SdkException catch (error) {
    throw AppFailure(
      error.message,
      action: switch (error.action) {
        ErrorAction_OpenScreen(:final field0) => OpenScreen(field0),
        ErrorAction_Retry() => const OfferRetry(),
        ErrorAction_RefreshSession() || ErrorAction_ShowMessage() => const ShowMessage(),
      },
      code: error.code,
      requestId: error.requestId,
      retryAfterSeconds: error.retryAfterSeconds,
      isOffline: error.isOffline,
    );
  }
}

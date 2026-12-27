import 'dart:io';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart';
import 'package:package_info_plus/package_info_plus.dart';
import 'package:path_provider/path_provider.dart';

import '../../../config/app_config.dart';
import 'generated/api/sdk.dart';
import 'generated/frb_generated.dart';

/// The SDK, opened once per isolate.
final sdkProvider = FutureProvider<Sdk>((ref) async {
  // On iOS the SDK is linked into the app itself.
  await RustLib.init(externalLibrary: Platform.isIOS ? ExternalLibrary.process(iKnowHowToUseIt: true) : null);
  final directory = await getApplicationSupportDirectory();
  final packageInfo = await PackageInfo.fromPlatform();
  return Sdk.open(baseUrl: AppConfig.apiBaseUrl, folder: directory.path, appVersion: packageInfo.version);
}, retry: (_, _) => null);

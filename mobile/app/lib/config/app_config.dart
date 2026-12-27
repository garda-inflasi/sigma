import 'package:flutter/services.dart';

enum AppFlavor { dev, staging, prod }

/// Settings fixed at build time. Nothing here can be changed on the phone.
abstract final class AppConfig {
  /// From `--dart-define-from-file=config/<flavor>.json`. Empty for `prod` until its host is decided.
  static const apiBaseUrl = String.fromEnvironment('API_BASE_URL');

  static AppFlavor get flavor => AppFlavor.values.asNameMap()[appFlavor] ?? AppFlavor.staging;
}

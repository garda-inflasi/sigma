import 'package:flutter/services.dart';

enum AppFlavor { dev, staging, prod }

/// Settings fixed at build time, from `config/<flavor>.json` and, when it exists, `config/<flavor>.local.json`.
/// Nothing here can be changed on the phone, and nothing here is a secret: everything can be read from the app.
abstract final class AppConfig {
  /// Empty for `prod` until its host is decided.
  static const apiBaseUrl = String.fromEnvironment('API_BASE_URL');

  /// Site whose links in emails open this app. Empty means none.
  static const publicHost = String.fromEnvironment('PUBLIC_HOST');

  /// OAuth client of the server, for which Google signs its answer. Empty hides the button.
  static const googleServerClientId = String.fromEnvironment('GOOGLE_SERVER_CLIENT_ID');

  /// Without a Firebase project there are no notifications, and everything else works.
  static const firebaseProjectId = String.fromEnvironment('FIREBASE_PROJECT_ID');
  static const firebaseSenderId = String.fromEnvironment('FIREBASE_SENDER_ID');
  static const firebaseAndroidAppId = String.fromEnvironment('FIREBASE_ANDROID_APP_ID');
  static const firebaseAndroidApiKey = String.fromEnvironment('FIREBASE_ANDROID_API_KEY');
  static const firebaseIosAppId = String.fromEnvironment('FIREBASE_IOS_APP_ID');
  static const firebaseIosApiKey = String.fromEnvironment('FIREBASE_IOS_API_KEY');

  static AppFlavor get flavor => AppFlavor.values.asNameMap()[appFlavor] ?? AppFlavor.staging;
}

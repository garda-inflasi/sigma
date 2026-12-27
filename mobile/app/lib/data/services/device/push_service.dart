import 'dart:async';
import 'dart:io';

import 'package:firebase_core/firebase_core.dart';
import 'package:firebase_messaging/firebase_messaging.dart';
import 'package:flutter_local_notifications/flutter_local_notifications.dart';

import '../../../config/app_config.dart';

/// What a message says, without the types of Firebase.
typedef PushMessage = ({Map<String, Object?> data, String? body});

/// Firebase Cloud Messaging. Does nothing at all without a Firebase project in the build. Never logs a token.
class PushService {
  PushService();

  static const _channel = AndroidNotificationChannel(
    // Also in AndroidManifest.xml.
    'work_updates',
    'Tugas dan harga',
    description: 'Tugas baru, tenggat, dan harga yang perlu diperiksa',
    importance: Importance.high,
  );

  Future<bool>? _isReady;

  bool get isConfigured =>
      AppConfig.firebaseProjectId.isNotEmpty &&
      AppConfig.firebaseSenderId.isNotEmpty &&
      _appId.isNotEmpty &&
      _apiKey.isNotEmpty;

  String get _appId => Platform.isIOS ? AppConfig.firebaseIosAppId : AppConfig.firebaseAndroidAppId;
  String get _apiKey => Platform.isIOS ? AppConfig.firebaseIosApiKey : AppConfig.firebaseAndroidApiKey;

  /// Notifications the officer tapped, also the one that started the app.
  Stream<PushMessage> watchOpened() async* {
    if (!await _prepare()) return;
    final first = await FirebaseMessaging.instance.getInitialMessage();
    if (first != null) yield _convert(first);
    yield* FirebaseMessaging.onMessageOpenedApp.map(_convert);
  }

  /// Messages that arrive while the app is on the screen. The phone itself does not show those.
  Stream<PushMessage> watchReceived() async* {
    if (await _prepare()) yield* FirebaseMessaging.onMessage.map(_convert);
  }

  // The server addresses phones by token, so the newer registration by installation id is of no use yet.
  // ignore: deprecated_member_use
  Stream<String> watchToken() => FirebaseMessaging.instance.onTokenRefresh;

  /// Null when the phone cannot get one now, e.g. without a signal. [watchToken] brings it later.
  Future<String?> token() async {
    if (!await _prepare()) return null;
    try {
      // ignore: deprecated_member_use
      return await FirebaseMessaging.instance.getToken();
    } on FirebaseException {
      return null;
    }
  }

  /// The old token stops working, whoever still has it.
  Future<void> deleteToken() async {
    if (!await _prepare()) return;
    try {
      // ignore: deprecated_member_use
      await FirebaseMessaging.instance.deleteToken();
    } on FirebaseException {
      // Without a signal. The server stops sending when the session ends.
    }
  }

  Future<bool> isAllowed() async {
    if (!await _prepare()) return false;
    final settings = await FirebaseMessaging.instance.getNotificationSettings();
    return settings.authorizationStatus == AuthorizationStatus.authorized;
  }

  Future<void> requestPermission() async {
    if (await _prepare()) await FirebaseMessaging.instance.requestPermission(badge: false);
  }

  /// Takes everything of this app out of the notification list.
  Future<void> clearShown() => FlutterLocalNotificationsPlugin().cancelAll();

  Future<bool> _prepare() => _isReady ??= _initialize();

  Future<bool> _initialize() async {
    if (!isConfigured) return false;
    try {
      await Firebase.initializeApp(
        options: FirebaseOptions(
          apiKey: _apiKey,
          appId: _appId,
          messagingSenderId: AppConfig.firebaseSenderId,
          projectId: AppConfig.firebaseProjectId,
        ),
      );
      await FlutterLocalNotificationsPlugin()
          .resolvePlatformSpecificImplementation<AndroidFlutterLocalNotificationsPlugin>()
          ?.createNotificationChannel(_channel);
      return true;
    } on FirebaseException {
      // A wrong project must not keep anybody from recording.
      return false;
    }
  }

  static PushMessage _convert(RemoteMessage message) =>
      (data: message.data, body: message.notification?.body);
}

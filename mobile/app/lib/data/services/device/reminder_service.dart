import 'package:flutter_local_notifications/flutter_local_notifications.dart';
import 'package:timezone/timezone.dart';

/// One local notification: prices have waited too long. Comes from the phone itself, so it works without a signal.
class ReminderService {
  ReminderService();

  static const _id = 1;
  static const _details = NotificationDetails(
    android: AndroidNotificationDetails('sync_reminder', 'Pengingat sinkronisasi'),
    iOS: DarwinNotificationDetails(),
  );

  final _plugin = FlutterLocalNotificationsPlugin();
  bool _isReady = false;

  Future<void> schedule(DateTime time, String message) async {
    await _prepare();
    await _plugin.zonedSchedule(
      id: _id,
      scheduledDate: TZDateTime.from(time, UTC),
      notificationDetails: _details,
      // A few minutes later is fine, and needs no permission for exact alarms.
      androidScheduleMode: AndroidScheduleMode.inexactAllowWhileIdle,
      title: 'Garda Lapangan',
      body: message,
    );
  }

  Future<void> cancel() async {
    await _prepare();
    await _plugin.cancel(id: _id);
  }

  Future<void> requestPermission() async {
    await _prepare();
    await _plugin
        .resolvePlatformSpecificImplementation<AndroidFlutterLocalNotificationsPlugin>()
        ?.requestNotificationsPermission();
    await _plugin
        .resolvePlatformSpecificImplementation<IOSFlutterLocalNotificationsPlugin>()
        ?.requestPermissions(alert: true, sound: true);
  }

  Future<void> _prepare() async {
    if (_isReady) return;
    await _plugin.initialize(
      settings: const InitializationSettings(
        android: AndroidInitializationSettings('@mipmap/ic_launcher'),
        iOS: DarwinInitializationSettings(
          requestAlertPermission: false,
          requestBadgePermission: false,
          requestSoundPermission: false,
        ),
      ),
    );
    _isReady = true;
  }
}

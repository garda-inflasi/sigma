import 'package:flutter/services.dart';

/// Clipboard for secrets, handled by `MainActivity` and `AppDelegate`.
class ClipboardService {
  const ClipboardService();

  static const _channel = MethodChannel('garda/device_privacy');

  /// Hidden from previews, kept on this phone, and cleared after a minute unless something else was copied.
  Future<void> copySensitive(String text) => _channel.invokeMethod('copySensitive', text);
}

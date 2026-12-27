import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../domain/models/app_notification.dart';
import '../../services/device/push_service.dart';
import '../../services/device/token_vault_service.dart';
import '../../services/sdk/generated/api/error.dart';
import '../../services/sdk/generated/api/sdk.dart';
import '../../services/sdk/sdk_service.dart';

/// Notifications of the server. Without them the app is complete; nothing here ever fails loudly.
abstract interface class PushRepository {
  /// Tapped, also the one that started the app.
  Stream<AppNotification> watchOpened();

  /// Arrived while the app is open. The same event comes once.
  Stream<AppNotification> watchReceived();

  /// Tells the server where this phone is. Cheap to call again.
  Future<void> register();

  /// After signing out: the token dies and what is still shown goes away.
  Future<void> forget();

  /// Whether the officer was never asked and the phone does not allow notifications yet.
  Future<bool> shouldAskPermission();

  /// Not asked again, whatever the answer. [isWanted] opens the question of the phone.
  Future<void> answerPermission({required bool isWanted});
}

final pushRepositoryProvider = Provider<PushRepository>((ref) {
  final repository = FirebasePushRepository(
    () => ref.read(sdkProvider.future),
    PushService(),
    const TokenVaultService(),
  );
  ref.onDispose(repository.dispose);
  return repository;
});

class FirebasePushRepository implements PushRepository {
  FirebasePushRepository(this._openSdk, this._push, this._vault);

  static const _asked = 'push_asked';
  static const _remembered = 50;

  final Future<Sdk> Function() _openSdk;
  final PushService _push;
  final TokenVaultService _vault;
  final _shown = <String>[];
  StreamSubscription<String>? _changes;

  /// What the server knows, to leave it alone when nothing changed.
  String? _registered;

  void dispose() => _changes?.cancel();

  @override
  Stream<AppNotification> watchOpened() => _push.watchOpened().map(_convert);

  @override
  Stream<AppNotification> watchReceived() => _push.watchReceived().map(_convert).where(_isNew);

  static AppNotification _convert(PushMessage message) =>
      AppNotification.fromMessage(message.data, message: message.body);

  bool _isNew(AppNotification notification) {
    final key = notification.key;
    if (key == null) return true;
    if (_shown.contains(key)) return false;
    _shown.add(key);
    if (_shown.length > _remembered) _shown.removeAt(0);
    return true;
  }

  @override
  Future<void> register() async {
    if (!_push.isConfigured) return;
    final token = await _push.token();
    _changes ??= _push.watchToken().listen(_send);
    if (token != null) await _send(token);
  }

  Future<void> _send(String token) async {
    if (token == _registered) return;
    try {
      await (await _openSdk()).registerPushToken(token: token);
      _registered = token;
    } on SdkException {
      // Tried again when the signal returns and at the next start.
    }
  }

  @override
  Future<void> forget() async {
    _registered = null;
    await _changes?.cancel();
    _changes = null;
    if (!_push.isConfigured) return;
    await _push.clearShown();
    await _push.deleteToken();
  }

  @override
  Future<bool> shouldAskPermission() async {
    if (!_push.isConfigured) return false;
    final (:value, :isReadable) = await _vault.readSetting(_asked);
    return isReadable && value == null && !await _push.isAllowed();
  }

  @override
  Future<void> answerPermission({required bool isWanted}) async {
    await _vault.write(_asked, 'yes');
    if (isWanted) await _push.requestPermission();
  }
}

import 'dart:async';

import 'package:clock/clock.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../data/repositories/auth/auth_repository.dart';
import '../../../data/repositories/security/app_lock_repository.dart';
import '../../../data/repositories/sync/sync_repository.dart';
import '../../../domain/models/app_lock.dart';
import '../../../domain/models/session_state.dart';
import 'sync_status_viewmodel.dart';

class AppLockState {
  const AppLockState({
    this.settings = const AppLockSettings(),
    this.deviceLock = DeviceLock.none,
    this.isHoldingPrices = false,
  });

  final AppLockSettings settings;
  final DeviceLock deviceLock;

  /// Prices that are only on this phone are always kept behind the lock.
  final bool isHoldingPrices;

  /// Without a PIN on the phone there is nothing to lock with, and recording goes on.
  bool get isActive => deviceLock != DeviceLock.none && (settings.isOn || isHoldingPrices);

  AppLockState _with({AppLockSettings? settings, DeviceLock? deviceLock, bool? isHoldingPrices}) =>
      AppLockState(
        settings: settings ?? this.settings,
        deviceLock: deviceLock ?? this.deviceLock,
        isHoldingPrices: isHoldingPrices ?? this.isHoldingPrices,
      );
}

final appLockViewModelProvider = NotifierProvider<AppLockViewModel, AppLockState>(AppLockViewModel.new);

/// Locks the app when it was left for too long, and opens it once the phone knows who is holding it.
class AppLockViewModel extends Notifier<AppLockState> {
  DateTime? _leftAt;

  /// The app itself opened the camera or a prompt, so being away is expected.
  int _errands = 0;
  bool _isAsking = false;

  AppLockRepository get _repository => ref.read(appLockRepositoryProvider);
  AuthRepository get _auth => ref.read(authRepositoryProvider);

  @override
  AppLockState build() {
    final holdsPrices = syncStatusProvider.select((status) => status.queue.unsentCount > 0);
    ref.listen(holdsPrices, (_, isHolding) => state = state._with(isHoldingPrices: isHolding));
    return AppLockState(isHoldingPrices: ref.read(holdsPrices));
  }

  Future<void> refresh() async {
    final settings = await _repository.settings();
    final deviceLock = await _repository.deviceLock();
    if (ref.mounted) state = state._with(settings: settings, deviceLock: deviceLock);
  }

  /// Before the first screen of a stored session.
  Future<void> lockAtStart() async {
    await refresh();
    if (state.deviceLock == DeviceLock.none) return;
    if (state.settings.isOn || await _holdsPrices()) _auth.lock();
  }

  Future<bool> _holdsPrices() async {
    try {
      return (await ref.read(syncRepositoryProvider).watchQueue().first).unsentCount > 0;
    } on Exception {
      return false;
    }
  }

  void leave() {
    if (_auth.session is SignedIn) _leftAt ??= clock.now();
  }

  /// True when the app is locked now.
  bool comeBack() {
    final leftAt = _leftAt;
    _leftAt = null;
    // A PIN may have been added or removed meanwhile.
    unawaited(refresh());
    if (leftAt == null || !state.isActive) return false;
    final delay = _errands > 0 && state.settings.delay == LockDelay.immediately
        ? LockDelay.oneMinute.duration
        : state.settings.delay.duration;
    final away = clock.now().difference(leftAt);
    // A clock that went back must not keep the app open.
    if (!away.isNegative && away < delay) return false;
    _auth.lock();
    return true;
  }

  /// Runs something that covers the app for a moment, such as the camera, without locking right behind it.
  Future<T> runErrand<T>(Future<T> Function() errand) async {
    _errands++;
    try {
      return await errand();
    } finally {
      _errands--;
    }
  }

  void hidePreview({required bool isHidden}) => _repository.hidePreview(isHidden: isHidden).ignore();

  Future<void> openSecuritySettings() => _repository.openSecuritySettings();

  /// Null when the app is open again or the officer changed their mind, otherwise what to tell them.
  Future<String?> unlock() async {
    if (_isAsking) return null;
    final result = await _ask('Buka kunci untuk melanjutkan');
    if (result == UnlockResult.unlocked) _auth.unlock();
    return _problem(result);
  }

  /// Asks who is holding the phone first. Null when it worked or was cancelled.
  Future<String?> setOn({required bool isOn}) async {
    final result = await _ask(isOn ? 'Nyalakan kunci aplikasi' : 'Matikan kunci aplikasi');
    if (result == UnlockResult.unlocked) {
      await _save(AppLockSettings(isOn: isOn, delay: state.settings.delay));
    }
    return _problem(result);
  }

  Future<void> setDelay(LockDelay delay) => _save(AppLockSettings(isOn: state.settings.isOn, delay: delay));

  Future<void> _save(AppLockSettings settings) async {
    await _repository.save(settings);
    if (ref.mounted) state = state._with(settings: settings);
  }

  Future<UnlockResult> _ask(String reason) async {
    _isAsking = true;
    try {
      return await runErrand(() => _repository.authenticate(reason));
    } finally {
      _isAsking = false;
    }
  }

  static String? _problem(UnlockResult result) => switch (result) {
    UnlockResult.unlocked || UnlockResult.cancelled => null,
    UnlockResult.lockedOut => 'Terlalu banyak percobaan. Kunci HP lalu buka dengan PIN, kemudian coba lagi.',
    UnlockResult.unavailable => 'HP ini belum bisa memeriksa sidik jari atau PIN. Masuk dengan kata sandi.',
  };
}

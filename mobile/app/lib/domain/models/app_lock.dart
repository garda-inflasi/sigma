/// How long the app may be left before it locks.
enum LockDelay {
  immediately(Duration.zero),
  oneMinute(Duration(minutes: 1)),
  fiveMinutes(Duration(minutes: 5));

  const LockDelay(this.duration);

  final Duration duration;
}

class AppLockSettings {
  const AppLockSettings({this.isOn = false, this.delay = LockDelay.oneMinute});

  final bool isOn;
  final LockDelay delay;
}

/// What this phone can check its owner with.
enum DeviceLock {
  /// No PIN, pattern or password: there is nothing to lock the app with.
  none,
  pin,
  biometric,
}

enum UnlockResult {
  unlocked,

  /// By the officer or by the system; asking again is fine.
  cancelled,

  /// Too many tries. The phone itself has to be unlocked first.
  lockedOut,

  /// The phone cannot check anybody any more.
  unavailable,
}

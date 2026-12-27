import 'dart:async';

import 'package:clock/clock.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../domain/models/app_failure.dart';
import '../themes/app_motion.dart';

/// Where a form stands: sending, refused, or waiting until the server listens again.
class FormStatus {
  const FormStatus({
    this.isBusy = false,
    this.error,
    this.errorCode,
    this.errorCount = 0,
    this.waitSeconds = 0,
  });

  final bool isBusy;
  final String? error;

  /// Code of the server, to put [error] at the right field.
  final String? errorCode;

  /// Grows with each refusal, so the form shakes again.
  final int errorCount;
  final int waitSeconds;

  bool get isWaiting => waitSeconds > 0;

  /// [error] with the time that is left.
  String? get message => error == null || !isWaiting
      ? error
      : '$error Coba lagi dalam ${waitSeconds ~/ 60}:${(waitSeconds % 60).toString().padLeft(2, '0')}.';
}

/// Sends one form at a time and turns failures into a [FormStatus].
mixin FormSubmission on Notifier<FormStatus> {
  Timer? _countdown;

  @override
  FormStatus build() {
    ref.onDispose(() => _countdown?.cancel());
    return const FormStatus();
  }

  /// False when refused, or when the form is already busy. [onFailure] may take over a failure by returning true.
  Future<bool> submit(
    Future<void> Function() send, {
    String offlineMessage = 'Belum ada sinyal. Coba lagi saat tersambung.',
    bool Function(AppFailure failure)? onFailure,
  }) async {
    if (state.isBusy || state.isWaiting) return false;
    state = FormStatus(isBusy: true, errorCount: state.errorCount);
    try {
      await send();
      if (ref.mounted) state = FormStatus(errorCount: state.errorCount);
      return true;
    } on AppFailure catch (failure) {
      if (!ref.mounted) return false;
      if (onFailure?.call(failure) ?? false) {
        state = FormStatus(errorCount: state.errorCount);
        return false;
      }
      reject(failure.isOffline ? offlineMessage : failure.message, code: failure.code);
      if (failure.retryAfterSeconds case final seconds? when seconds > 0) _wait(seconds);
      return false;
    }
  }

  void reject(String message, {String? code}) =>
      state = FormStatus(error: message, errorCode: code, errorCount: state.errorCount + 1);

  void clearError() {
    if (state.error != null && !state.isWaiting) state = FormStatus(errorCount: state.errorCount);
  }

  void _wait(int seconds) {
    // Counted from the clock: timers stand still while the app is in the background.
    final end = clock.now().add(AppMotion.countdownTick * seconds);
    void tick() {
      final left = (end.difference(clock.now()).inMilliseconds / 1000).ceil();
      if (left <= 0) _countdown?.cancel();
      state = FormStatus(
        error: left > 0 ? state.error : null,
        errorCount: state.errorCount,
        waitSeconds: left > 0 ? left : 0,
      );
    }

    _countdown?.cancel();
    _countdown = Timer.periodic(AppMotion.countdownTick, (_) => tick());
    tick();
  }
}

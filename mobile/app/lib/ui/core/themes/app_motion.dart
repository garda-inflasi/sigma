import 'package:flutter/widgets.dart';

/// Every curve and duration. [of] is the one place that turns motion off.
class AppMotion {
  /// Step of a countdown.
  static const countdownTick = Duration(seconds: 1);

  const AppMotion({required this.isEnabled});

  factory AppMotion.of(BuildContext context) =>
      AppMotion(isEnabled: !MediaQuery.disableAnimationsOf(context));

  /// False when the phone asks for less motion: durations are zero and nothing pulses or spins.
  final bool isEnabled;

  static const standard = Cubic(0.22, 1, 0.36, 1);
  static const pop = Cubic(0.34, 1.4, 0.64, 1);
  static const exit = Cubic(0.4, 0, 1, 1);
  static const spring = SpringDescription(mass: 1, stiffness: 360, damping: 32);

  /// How far things travel.
  static const riseDistance = 14.0;
  static const pushDistance = 32.0;
  static const shakeDistance = 6.0;
  static const pressedScale = 0.975;
  static const pulseRadius = 10.0;

  Duration get tab => _milliseconds(440);
  Duration get push => _milliseconds(420);
  Duration get rise => _milliseconds(460);
  Duration get sheetEnter => _milliseconds(480);
  Duration get sheetExit => _milliseconds(240);
  Duration get press => _milliseconds(200);
  Duration get popIn => _milliseconds(420);
  Duration get toastEnter => _milliseconds(420);
  Duration get toastExit => _milliseconds(240);
  Duration get shake => _milliseconds(420);
  Duration get knob => _milliseconds(320);
  Duration get colorChange => _milliseconds(350);
  Duration get progressBar => _milliseconds(700);
  Duration get progressRing => _milliseconds(800);

  /// Rows appear one after another, at most twelve of them.
  Duration stagger(int index) => _milliseconds(40 * index.clamp(0, 12));

  // Repeating: only started when [isEnabled].
  static const spin = Duration(milliseconds: 1400);
  static const pulse = Duration(seconds: 2);
  static const caret = Duration(seconds: 1);
  static const shimmer = Duration(milliseconds: 1400);

  // Waiting times, not motion, so they never become zero.
  static const toastVisible = Duration(milliseconds: 2600);
  static const shimmerDelay = Duration(milliseconds: 300);

  /// After saving, the task sheet opens once Tugas has settled.
  static const reopenSheetDelay = Duration(milliseconds: 380);
  static const announcePriceDelay = Duration(milliseconds: 500);

  /// The officer reads that the signal is back before sending starts.
  static const syncAfterSignalDelay = Duration(milliseconds: 700);

  /// A signal that comes and goes is announced at most this often.
  static const signalToastInterval = Duration(seconds: 3);

  /// Longer than any page takes to slide away.
  static const lockCover = Duration(milliseconds: 600);

  /// A GPS point may be used again for the same market.
  static const locationReuse = Duration(seconds: 60);

  Duration _milliseconds(int value) => isEnabled ? Duration(milliseconds: value) : Duration.zero;
}

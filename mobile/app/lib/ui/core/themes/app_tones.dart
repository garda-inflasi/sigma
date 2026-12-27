import 'package:flutter/material.dart';

/// Colours of one meaning: soft background, ink for text on it, dot, and border.
class Tone {
  const Tone({required this.soft, required this.ink, required this.dot, required this.border});

  final Color soft;
  final Color ink;
  final Color dot;
  final Color border;
}

class AppTones extends ThemeExtension<AppTones> {
  const AppTones({
    required this.success,
    required this.warning,
    required this.danger,
    required this.accent,
    required this.neutral,
    required this.info,
    required this.sharpDrop,
    required this.drop,
    required this.sharpRise,
  });

  static const light = AppTones(
    success: Tone(
      soft: Color(0xFFECFDF5),
      ink: Color(0xFF047857),
      dot: Color(0xFF10B981),
      border: Color(0xFFD1FAE5),
    ),
    warning: Tone(
      soft: Color(0xFFFFFBEB),
      ink: Color(0xFFB45309),
      dot: Color(0xFFF59E0B),
      border: Color(0xFFFDE68A),
    ),
    danger: Tone(
      soft: Color(0xFFFEF2F2),
      ink: Color(0xFFB91C1C),
      dot: Color(0xFFEF4444),
      border: Color(0xFFFECACA),
    ),
    accent: Tone(
      soft: Color(0xFFF0FDFA),
      ink: Color(0xFF0F766E),
      dot: Color(0xFF0D9488),
      border: Color(0xFFCCFBF1),
    ),
    neutral: Tone(
      soft: Color(0xFFF3F4F6),
      ink: Color(0xFF4B5563),
      dot: Color(0xFFB5BAC3),
      border: Color(0xFFECEEF1),
    ),
    info: Tone(
      soft: Color(0xFFEFF6FF),
      ink: Color(0xFF1D4ED8),
      dot: Color(0xFF3B82F6),
      border: Color(0xFFDBEAFE),
    ),
    sharpDrop: Tone(
      soft: Color(0xFFDBEAFE),
      ink: Color(0xFF1D4ED8),
      dot: Color(0xFF3B82F6),
      border: Color(0xFFDBEAFE),
    ),
    drop: Tone(
      soft: Color(0xFFEFF6FF),
      ink: Color(0xFF2563EB),
      dot: Color(0xFF3B82F6),
      border: Color(0xFFDBEAFE),
    ),
    sharpRise: Tone(
      soft: Color(0xFFFEF3C7),
      ink: Color(0xFFB45309),
      dot: Color(0xFFF59E0B),
      border: Color(0xFFFDE68A),
    ),
  );

  final Tone success;
  final Tone warning;
  final Tone danger;
  final Tone accent;
  final Tone neutral;
  final Tone info;

  /// Only for the deviation from the median; the other steps use the tones above.
  final Tone sharpDrop;
  final Tone drop;
  final Tone sharpRise;

  @override
  AppTones copyWith() => this;

  @override
  AppTones lerp(AppTones? other, double t) => t < 0.5 ? this : other ?? this;
}

extension AppTonesContext on BuildContext {
  AppTones get tones => Theme.of(this).extension<AppTones>()!;
}

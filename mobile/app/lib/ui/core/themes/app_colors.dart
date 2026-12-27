import 'package:flutter/material.dart';

/// Colours named by purpose, so a dark theme only adds another instance.
class AppColors extends ThemeExtension<AppColors> {
  const AppColors({
    required this.canvas,
    required this.surface,
    required this.fill,
    required this.fillStrong,
    required this.segment,
    required this.track,
    required this.border,
    required this.fieldBorder,
    required this.text,
    required this.textMedium,
    required this.textMuted,
    required this.primary,
    required this.onPrimary,
    required this.onPrimaryMuted,
    required this.accent,
    required this.accentInk,
    required this.accentSoft,
    required this.accentOnPrimary,
    required this.focusRing,
    required this.avatar,
    required this.danger,
    required this.dangerInk,
    required this.disabled,
    required this.badge,
    required this.scrim,
    required this.initials,
    required this.map,
  });

  static const light = AppColors(
    canvas: Color(0xFFF5F7F8),
    surface: Color(0xFFFFFFFF),
    fill: Color(0xFFF8F9FA),
    fillStrong: Color(0xFFF3F4F6),
    segment: Color(0xFFEAECEF),
    track: Color(0xFFF1F3F5),
    border: Color(0xFFECEEF1),
    fieldBorder: Color(0xFFD1D5DB),
    text: Color(0xFF111827),
    textMedium: Color(0xFF4B5563),
    textMuted: Color(0xFF6B7280),
    primary: Color(0xFF18181B),
    onPrimary: Color(0xFFFAFAFA),
    onPrimaryMuted: Color(0xFFD1D5DB),
    accent: Color(0xFF0D9488),
    accentInk: Color(0xFF0F766E),
    accentSoft: Color(0xFFF0FDFA),
    accentOnPrimary: Color(0xFF5EEAD4),
    focusRing: Color(0x240D9488),
    avatar: Color(0xFF134E4A),
    danger: Color(0xFFDC2626),
    dangerInk: Color(0xFFB91C1C),
    disabled: Color(0xFFE5E7EB),
    badge: Color(0xFFF59E0B),
    scrim: Color(0x6B0C0D10),
    initials: [
      (Color(0xFFFEF3C7), Color(0xFFB45309)),
      (Color(0xFFFEE2E2), Color(0xFFB91C1C)),
      (Color(0xFFDCFCE7), Color(0xFF15803D)),
      (Color(0xFFE0E7FF), Color(0xFF4338CA)),
      (Color(0xFFCCFBF1), Color(0xFF0F766E)),
      (Color(0xFFFAE8FF), Color(0xFFA21CAF)),
    ],
    map: MapColors(
      ground: Color(0xFFEEF4F3),
      grid: Color(0xFFE0EBE9),
      road: Color(0xFFFFFFFF),
      area: Color(0x1A0D9488),
      inside: Color(0xFF2563EB),
      outside: Color(0xFFDC2626),
      veil: Color(0xBFF5F7F8),
    ),
  );

  final Color canvas;
  final Color surface;
  final Color fill;
  final Color fillStrong;
  final Color segment;
  final Color track;
  final Color border;
  final Color fieldBorder;
  final Color text;
  final Color textMedium;
  final Color textMuted;
  final Color primary;
  final Color onPrimary;
  final Color onPrimaryMuted;

  /// Never for text: use [accentInk].
  final Color accent;
  final Color accentInk;
  final Color accentSoft;
  final Color accentOnPrimary;
  final Color focusRing;
  final Color avatar;
  final Color danger;
  final Color dangerInk;
  final Color disabled;
  final Color badge;
  final Color scrim;

  /// Background and ink of a thumbnail without a photo.
  final List<(Color, Color)> initials;
  final MapColors map;

  @override
  AppColors copyWith() => this;

  @override
  AppColors lerp(AppColors? other, double t) => t < 0.5 ? this : other ?? this;
}

class MapColors {
  const MapColors({
    required this.ground,
    required this.grid,
    required this.road,
    required this.area,
    required this.inside,
    required this.outside,
    required this.veil,
  });

  final Color ground;
  final Color grid;
  final Color road;
  final Color area;
  final Color inside;
  final Color outside;
  final Color veil;
}

extension AppColorsContext on BuildContext {
  AppColors get colors => Theme.of(this).extension<AppColors>()!;
}

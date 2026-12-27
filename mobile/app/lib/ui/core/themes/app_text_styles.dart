import 'package:flutter/material.dart';

import 'app_colors.dart';

/// Type scale. Styles carry the default ink; widgets change only colour or weight.
class AppTextStyles extends ThemeExtension<AppTextStyles> {
  AppTextStyles(AppColors colors)
    : price = _style(_jakarta, 800, 38, 1.08, colors.text, tracking: -0.03),
      signInTitle = _style(_jakarta, 800, 30, 1.12, colors.text, tracking: -0.02),
      screenTitle = _style(_jakarta, 800, 24, 1.2, colors.text, tracking: -0.02),
      sheetTitle = _style(_jakarta, 800, 20, 1.25, colors.text, tracking: -0.02),
      pageTitle = _style(_jakarta, 700, 18, 24 / 18, colors.text, tracking: -0.02),
      cardTitle = _style(_jakarta, 700, 16, 22 / 16, colors.text, tracking: -0.02),
      sectionTitle = _style(_jakarta, 700, 14, 1.3, colors.text, tracking: -0.02),
      keypadDigit = _style(_jakarta, 600, 20, 1.2, colors.text),
      button = _style(_inter, 600, 15, 1.2, colors.text),
      body = _style(_inter, 400, 14, 1.4, colors.text),
      caption = _style(_inter, 400, 12, 1.4, colors.textMuted),
      header = _style(_plex, 600, 15, 20 / 15, colors.text),
      headerCaption = _style(_plex, 400, 12, 16 / 12, colors.textMuted),
      tabLabel = _style(_plex, 500, 11, 16 / 11, colors.textMuted),
      code = _style(_mono, 500, 12, 1.35, colors.textMuted);

  static const _jakarta = 'PlusJakartaSans';
  static const _inter = 'Inter';
  static const _plex = 'IBMPlexSans';
  static const _mono = 'JetBrainsMono';

  /// [tracking] in em, as in the design.
  static TextStyle _style(
    String family,
    int weight,
    double size,
    double height,
    Color color, {
    double tracking = 0,
  }) => TextStyle(
    fontFamily: family,
    fontWeight: FontWeight.values[weight ~/ 100 - 1],
    fontSize: size,
    height: height,
    color: color,
    letterSpacing: tracking * size,
    fontFeatures: const [FontFeature.tabularFigures()],
    leadingDistribution: TextLeadingDistribution.even,
  );

  final TextStyle price;
  final TextStyle signInTitle;
  final TextStyle screenTitle;
  final TextStyle sheetTitle;
  final TextStyle pageTitle;
  final TextStyle cardTitle;
  final TextStyle sectionTitle;
  final TextStyle keypadDigit;
  final TextStyle button;
  final TextStyle body;
  final TextStyle caption;
  final TextStyle header;
  final TextStyle headerCaption;
  final TextStyle tabLabel;
  final TextStyle code;

  @override
  AppTextStyles copyWith() => this;

  @override
  AppTextStyles lerp(AppTextStyles? other, double t) => t < 0.5 ? this : other ?? this;
}

extension AppTextStylesContext on BuildContext {
  AppTextStyles get textStyles => Theme.of(this).extension<AppTextStyles>()!;
}

extension TextStyleVariants on TextStyle {
  TextStyle get medium => copyWith(fontWeight: FontWeight.w500);
  TextStyle get semiBold => copyWith(fontWeight: FontWeight.w600);
  TextStyle get bold => copyWith(fontWeight: FontWeight.w700);
  TextStyle colored(Color color) => copyWith(color: color);

  /// Tracking of the scale is in em, so it follows the size.
  TextStyle sized(double size) =>
      copyWith(fontSize: size, letterSpacing: (letterSpacing ?? 0) * size / (fontSize ?? size));
}

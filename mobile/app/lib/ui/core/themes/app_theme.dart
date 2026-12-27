import 'package:flutter/material.dart';

import 'app_colors.dart';
import 'app_text_styles.dart';
import 'app_tones.dart';

abstract final class AppTheme {
  static final light = _build(AppColors.light, AppTones.light, Brightness.light);

  static ThemeData _build(AppColors colors, AppTones tones, Brightness brightness) {
    final textStyles = AppTextStyles(colors);
    return ThemeData(
      brightness: brightness,
      colorScheme: ColorScheme(
        brightness: brightness,
        primary: colors.primary,
        onPrimary: colors.onPrimary,
        secondary: colors.accent,
        onSecondary: colors.surface,
        secondaryContainer: colors.accentSoft,
        onSecondaryContainer: colors.accentInk,
        error: colors.danger,
        onError: colors.surface,
        errorContainer: tones.danger.soft,
        onErrorContainer: colors.dangerInk,
        surface: colors.surface,
        onSurface: colors.text,
        onSurfaceVariant: colors.textMuted,
        outline: colors.fieldBorder,
        outlineVariant: colors.border,
        scrim: colors.scrim,
      ),
      scaffoldBackgroundColor: colors.canvas,
      fontFamily: textStyles.body.fontFamily,
      textTheme: TextTheme(
        titleLarge: textStyles.sheetTitle,
        bodyLarge: textStyles.body,
        bodyMedium: textStyles.body,
        bodySmall: textStyles.caption,
        labelLarge: textStyles.button,
      ),
      textSelectionTheme: TextSelectionThemeData(
        cursorColor: colors.accent,
        selectionHandleColor: colors.accent,
        selectionColor: colors.focusRing,
      ),
      // Pressing scales instead (see Pressable).
      splashFactory: NoSplash.splashFactory,
      highlightColor: Colors.transparent,
      extensions: [colors, tones, textStyles],
    );
  }
}

import 'package:flutter/material.dart';

import '../themes/app_colors.dart';
import '../themes/app_dimens.dart';
import '../themes/app_motion.dart';
import '../themes/app_text_styles.dart';
import '../themes/app_tones.dart';
import 'motion.dart';
import 'pressable.dart';

enum GlButtonVariant { primary, secondary, soft, danger, text }

enum GlButtonSize {
  /// Main action of a screen or sheet.
  large(52, AppDimens.radiusMedium, 15),
  medium(46, AppDimens.radiusField, 14),
  small(44, AppDimens.radiusField, 14),

  /// Inside a row.
  compact(34, AppDimens.radiusSmall, 13);

  const GlButtonSize(this.height, this.radius, this.fontSize);

  final double height;
  final BorderRadius radius;
  final double fontSize;
}

class GlButton extends StatelessWidget {
  const GlButton({
    super.key,
    required this.label,
    required this.onPressed,
    this.variant = GlButtonVariant.primary,
    this.size = GlButtonSize.large,
    this.leading,
    this.trailingIcon,
    this.isEnabled = true,
    this.isBusy = false,
    this.isExpanded = true,
    this.semanticLabel,
  });

  final String label;

  /// Also called while [isEnabled] is false, to answer with the reason. Never while [isBusy].
  final VoidCallback? onPressed;
  final GlButtonVariant variant;
  final GlButtonSize size;

  /// An [Icon] takes the colour of the label.
  final Widget? leading;
  final IconData? trailingIcon;
  final bool isEnabled;
  final bool isBusy;
  final bool isExpanded;
  final String? semanticLabel;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final tones = context.tones;
    final (Color background, Color ink, Color? border) = !isEnabled
        ? (colors.disabled, colors.textMedium, null)
        : switch (variant) {
            GlButtonVariant.primary => (colors.primary, colors.onPrimary, null),
            GlButtonVariant.secondary => (
              size == GlButtonSize.compact ? colors.fill : colors.surface,
              size == GlButtonSize.compact ? colors.accentInk : colors.text,
              size == GlButtonSize.compact ? colors.border : colors.fieldBorder,
            ),
            GlButtonVariant.soft => (tones.accent.soft, tones.accent.ink, null),
            GlButtonVariant.danger => (tones.danger.soft, tones.danger.ink, tones.danger.border),
            GlButtonVariant.text => (Colors.transparent, colors.accentInk, null),
          };
    final style = context.textStyles.button.sized(size.fontSize).colored(ink);
    final content = Row(
      mainAxisSize: MainAxisSize.min,
      mainAxisAlignment: MainAxisAlignment.center,
      children: [
        if (leading != null) ...[
          IconTheme(
            data: IconThemeData(color: ink, size: 18),
            child: leading!,
          ),
          const SizedBox(width: 10),
        ],
        Flexible(
          child: Text(label, style: style, maxLines: 1, overflow: TextOverflow.ellipsis),
        ),
        if (trailingIcon != null) ...[
          const SizedBox(width: AppDimens.space1),
          Icon(trailingIcon, color: ink, size: 14),
        ],
      ],
    );
    return Pressable(
      onPressed: isBusy ? null : onPressed,
      isEnabled: isEnabled && !isBusy,
      semanticLabel: isBusy ? '${semanticLabel ?? label}, sedang diproses' : semanticLabel,
      child: AnimatedContainer(
        duration: AppMotion.of(context).colorChange,
        width: isExpanded ? double.infinity : null,
        constraints: BoxConstraints(minHeight: size.height),
        padding: EdgeInsets.symmetric(horizontal: variant == GlButtonVariant.text ? 0 : AppDimens.space3),
        decoration: BoxDecoration(
          color: background,
          borderRadius: size.radius,
          border: border == null ? null : Border.all(color: border),
        ),
        child: Center(
          widthFactor: 1,
          heightFactor: 1,
          child: Stack(
            alignment: Alignment.center,
            children: [
              // Keeps its place, so the button does not change width.
              Opacity(opacity: isBusy ? 0 : 1, child: content),
              if (isBusy) _Spinner(color: ink),
            ],
          ),
        ),
      ),
    );
  }
}

class _Spinner extends StatelessWidget {
  const _Spinner({required this.color});

  final Color color;

  @override
  Widget build(BuildContext context) => Spin(
    child: SizedBox.square(
      dimension: 20,
      child: CircularProgressIndicator(value: 0.7, strokeWidth: 2, color: color),
    ),
  );
}

/// Square button with only an icon, so [semanticLabel] is required.
class GlIconButton extends StatelessWidget {
  const GlIconButton({
    super.key,
    required this.icon,
    required this.semanticLabel,
    required this.onPressed,
    this.size = 44,
    this.isSoft = false,
    this.isSpinning = false,
  });

  final IconData icon;
  final String semanticLabel;
  final VoidCallback? onPressed;
  final double size;

  /// Teal on a soft background, instead of white with a border.
  final bool isSoft;
  final bool isSpinning;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    return Pressable(
      onPressed: onPressed,
      semanticLabel: semanticLabel,
      child: Container(
        width: size,
        height: size,
        decoration: BoxDecoration(
          color: isSoft ? colors.accentSoft : colors.surface,
          borderRadius: AppDimens.radiusField,
          border: isSoft ? null : Border.all(color: colors.border),
        ),
        child: Spin(
          isActive: isSpinning,
          child: Icon(icon, size: 20, color: isSoft ? colors.accentInk : colors.text),
        ),
      ),
    );
  }
}

import 'package:flutter/material.dart';

import '../themes/app_colors.dart';
import '../themes/app_dimens.dart';
import '../themes/app_text_styles.dart';
import '../themes/app_tones.dart';

/// Centres [child] and stops it from growing wider than a large phone.
class ContentWidth extends StatelessWidget {
  const ContentWidth({super.key, this.alignment = Alignment.topCenter, required this.child});

  final AlignmentGeometry alignment;
  final Widget child;

  @override
  Widget build(BuildContext context) => Align(
    alignment: alignment,
    heightFactor: alignment == Alignment.bottomCenter ? 1 : null,
    child: ConstrainedBox(
      constraints: const BoxConstraints(maxWidth: AppDimens.maxContentWidth),
      child: child,
    ),
  );
}

/// White card with a thin border.
class GlCard extends StatelessWidget {
  const GlCard({
    super.key,
    required this.child,
    this.padding = const EdgeInsets.all(AppDimens.space4),
    this.borderRadius = AppDimens.radiusCard,
    this.shadow = AppDimens.cardShadow,
    this.color,
    this.borderColor,
  });

  final Widget child;
  final EdgeInsetsGeometry padding;
  final BorderRadius borderRadius;
  final List<BoxShadow> shadow;
  final Color? color;
  final Color? borderColor;

  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(
      color: color ?? context.colors.surface,
      borderRadius: borderRadius,
      border: Border.all(color: borderColor ?? context.colors.border),
      boxShadow: shadow,
    ),
    child: ClipRRect(
      borderRadius: borderRadius,
      child: Padding(padding: padding, child: child),
    ),
  );
}

/// Rows separated by thin lines, in one card.
class GlListCard extends StatelessWidget {
  const GlListCard({super.key, required this.children, this.borderRadius = AppDimens.radiusList});

  final List<Widget> children;
  final BorderRadius borderRadius;

  @override
  Widget build(BuildContext context) => GlCard(
    padding: EdgeInsets.zero,
    borderRadius: borderRadius,
    child: Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        for (final (index, child) in children.indexed) ...[
          if (index > 0)
            SizedBox(
              height: 1,
              child: ColoredBox(color: context.colors.border, child: const SizedBox.expand()),
            ),
          child,
        ],
      ],
    ),
  );
}

/// Heading of a day in a list, e.g. "HARI INI · 7 ENTRI".
class DayHeading extends StatelessWidget {
  const DayHeading(this.label, {super.key});

  final String label;

  @override
  Widget build(BuildContext context) => Semantics(
    header: true,
    child: Text(
      label.toUpperCase(),
      semanticsLabel: label,
      style: context.textStyles.caption.semiBold.copyWith(letterSpacing: 0.6),
    ),
  );
}

/// Coloured box with an icon: something the officer should know before going on.
class NoticeBox extends StatelessWidget {
  const NoticeBox({super.key, required this.tone, required this.icon, required this.child});

  final Tone tone;
  final IconData icon;
  final Widget child;

  @override
  Widget build(BuildContext context) => GlCard(
    color: tone.soft,
    borderColor: tone.border,
    borderRadius: AppDimens.radiusMedium,
    shadow: const [],
    child: Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: AppDimens.space3,
      children: [
        Icon(icon, size: 18, color: tone.ink),
        Expanded(child: child),
      ],
    ),
  );
}

/// Dashed outline: something that is still empty.
class DashedBorder extends StatelessWidget {
  const DashedBorder({
    super.key,
    required this.color,
    required this.borderRadius,
    this.strokeWidth = 1.5,
    required this.child,
  });

  final Color color;
  final BorderRadius borderRadius;
  final double strokeWidth;
  final Widget child;

  @override
  Widget build(BuildContext context) =>
      CustomPaint(foregroundPainter: _DashedBorderPainter(color, borderRadius, strokeWidth), child: child);
}

class _DashedBorderPainter extends CustomPainter {
  const _DashedBorderPainter(this.color, this.borderRadius, this.strokeWidth);

  final Color color;
  final BorderRadius borderRadius;
  final double strokeWidth;

  @override
  void paint(Canvas canvas, Size size) {
    final outline = borderRadius.toRRect((Offset.zero & size).deflate(strokeWidth / 2));
    paintDashed(canvas, Path()..addRRect(outline), color, strokeWidth);
  }

  @override
  bool shouldRepaint(_DashedBorderPainter oldDelegate) =>
      color != oldDelegate.color ||
      borderRadius != oldDelegate.borderRadius ||
      strokeWidth != oldDelegate.strokeWidth;
}

void paintDashed(Canvas canvas, Path path, Color color, double strokeWidth) {
  const dash = 4.0;
  const gap = 3.0;
  final paint = Paint()
    ..color = color
    ..style = PaintingStyle.stroke
    ..strokeWidth = strokeWidth;
  for (final metric in path.computeMetrics()) {
    for (var start = 0.0; start < metric.length; start += dash + gap) {
      canvas.drawPath(metric.extractPath(start, start + dash), paint);
    }
  }
}

/// True when the height between the system bars is too small for the normal Input layout.
bool isCompactHeight(BuildContext context) {
  final media = MediaQuery.of(context);
  return media.size.height - media.viewPadding.vertical < AppDimens.compactBelowHeight;
}

/// Distance of the floating nav from the bottom of the screen.
double navBottomOffset(BuildContext context) {
  final inset = MediaQuery.viewPaddingOf(context).bottom;
  final gap = isCompactHeight(context) ? AppDimens.navBottomGapCompact : AppDimens.navBottomGap;
  // A gesture bar is thin and see-through, so the design's gap already clears it. A button bar is not.
  return inset > AppDimens.maxGestureBar ? inset + AppDimens.navBottomGapCompact : gap;
}

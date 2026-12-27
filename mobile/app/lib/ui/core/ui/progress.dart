import 'dart:math';

import 'package:flutter/material.dart';

import '../themes/app_colors.dart';
import '../themes/app_dimens.dart';
import '../themes/app_motion.dart';
import '../themes/app_text_styles.dart';

class ProgressBar extends StatelessWidget {
  const ProgressBar({super.key, required this.value, this.height = 8, this.color});

  /// 0 to 1.
  final double value;
  final double height;
  final Color? color;

  @override
  Widget build(BuildContext context) => ExcludeSemantics(
    child: ClipRRect(
      borderRadius: AppDimens.radiusFull,
      child: SizedBox(
        width: double.infinity,
        height: height,
        child: ColoredBox(
          color: context.colors.track,
          child: TweenAnimationBuilder<double>(
            tween: Tween(end: value.clamp(0, 1)),
            duration: AppMotion.of(context).progressBar,
            curve: AppMotion.standard,
            builder: (_, value, child) =>
                FractionallySizedBox(alignment: Alignment.centerLeft, widthFactor: value, child: child),
            child: DecoratedBox(
              decoration: BoxDecoration(
                color: color ?? context.colors.accent,
                borderRadius: AppDimens.radiusFull,
              ),
            ),
          ),
        ),
      ),
    ),
  );
}

class ProgressRing extends StatelessWidget {
  const ProgressRing({super.key, required this.value, this.size = 76});

  /// 0 to 1.
  final double value;
  final double size;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final percent = (value.clamp(0, 1) * 100).round();
    return Semantics(
      label: 'Progres hari ini $percent persen',
      excludeSemantics: true,
      child: TweenAnimationBuilder<double>(
        tween: Tween(end: value.clamp(0, 1)),
        duration: AppMotion.of(context).progressRing,
        curve: AppMotion.standard,
        builder: (_, value, child) =>
            CustomPaint(painter: _RingPainter(value, colors.accentSoft, colors.accent), child: child),
        child: SizedBox.square(
          dimension: size,
          child: Center(
            child: Text(
              '$percent%',
              textScaler: TextScaler.noScaling,
              style: context.textStyles.price.sized(16),
            ),
          ),
        ),
      ),
    );
  }
}

class _RingPainter extends CustomPainter {
  const _RingPainter(this.value, this.track, this.fill);

  static const _stroke = 9.0;

  final double value;
  final Color track;
  final Color fill;

  @override
  void paint(Canvas canvas, Size size) {
    final paint = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = _stroke
      ..strokeCap = StrokeCap.round;
    final area = Rect.fromCircle(center: size.center(Offset.zero), radius: size.width * 32 / 76);
    canvas.drawOval(area, paint..color = track);
    if (value > 0) canvas.drawArc(area, -pi / 2, 2 * pi * value, false, paint..color = fill);
  }

  @override
  bool shouldRepaint(_RingPainter oldDelegate) =>
      value != oldDelegate.value || track != oldDelegate.track || fill != oldDelegate.fill;
}

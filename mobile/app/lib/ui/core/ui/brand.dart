import 'package:flutter/material.dart';

import '../themes/app_dimens.dart';
import '../themes/brand_colors.dart';

/// Logo of the design, drawn as a vector.
class AppLogo extends StatelessWidget {
  const AppLogo({super.key, this.size = 34});

  final double size;

  @override
  Widget build(BuildContext context) => CustomPaint(size: Size.square(size), painter: const _LogoPainter());
}

class _LogoPainter extends CustomPainter {
  const _LogoPainter();

  @override
  void paint(Canvas canvas, Size size) {
    canvas.scale(size.width / 36);
    canvas.drawRRect(
      RRect.fromRectAndRadius(const Rect.fromLTWH(0, 0, 36, 36), AppDimens.radiusLogo),
      Paint()..color = BrandColors.ground,
    );
    final guide = Paint()
      ..color = BrandColors.guide
      ..strokeWidth = 1.2;
    for (final y in const [13.0, 24.0]) {
      for (var x = 7.0; x < 29; x += 4.4) {
        canvas.drawLine(Offset(x, y), Offset((x + 2).clamp(7, 29), y), guide);
      }
    }
    canvas.drawPath(
      Path()
        ..moveTo(7, 25)
        ..relativeCubicTo(5, 0, 6, -12, 11, -10)
        ..relativeCubicTo(5, 2, 6, 5, 9.5, 3),
      Paint()
        ..color = BrandColors.line
        ..style = PaintingStyle.stroke
        ..strokeCap = StrokeCap.round
        ..strokeWidth = 2.2,
    );
    canvas.drawCircle(const Offset(27.5, 18), 2.1, Paint()..color = BrandColors.point);
  }

  @override
  bool shouldRepaint(_LogoPainter oldDelegate) => false;
}

/// Mark of the "Masuk dengan Google" button. Google does not allow changing its colours.
class GoogleIcon extends StatelessWidget {
  const GoogleIcon({super.key, this.size = 18});

  final double size;

  @override
  Widget build(BuildContext context) => CustomPaint(size: Size.square(size), painter: const _GooglePainter());
}

class _GooglePainter extends CustomPainter {
  const _GooglePainter();

  @override
  void paint(Canvas canvas, Size size) {
    canvas.scale(size.width / 24);
    void fill(Color color, Path path) => canvas.drawPath(path..close(), Paint()..color = color);
    fill(
      BrandColors.googleBlue,
      Path()
        ..moveTo(21.6, 12.2)
        ..relativeCubicTo(0, -0.7, -0.1, -1.4, -0.2, -2)
        ..lineTo(12, 10.2)
        ..relativeLineTo(0, 3.8)
        ..relativeLineTo(5.4, 0)
        ..relativeArcToPoint(const Offset(-2, 3), radius: AppDimens.googleInner)
        ..relativeLineTo(0, 2.5)
        ..relativeLineTo(3.2, 0)
        ..relativeCubicTo(1.9, -1.7, 3, -4.3, 3, -7.3),
    );
    fill(
      BrandColors.googleGreen,
      Path()
        ..moveTo(12, 22)
        ..relativeCubicTo(2.7, 0, 5, -0.9, 6.6, -2.4)
        ..relativeLineTo(-3.2, -2.5)
        ..relativeCubicTo(-0.9, 0.6, -2, 1, -3.4, 1)
        ..relativeCubicTo(-2.6, 0, -4.8, -1.8, -5.6, -4.1)
        ..lineTo(3.1, 14)
        ..relativeLineTo(0, 2.6)
        ..arcToPoint(const Offset(12, 22), radius: AppDimens.googleOuter, clockwise: false),
    );
    fill(
      BrandColors.googleYellow,
      Path()
        ..moveTo(6.4, 14)
        ..relativeArcToPoint(const Offset(0, -3.9), radius: AppDimens.googleHole)
        ..lineTo(6.4, 7.5)
        ..lineTo(3.1, 7.5)
        ..relativeArcToPoint(const Offset(0, 9), radius: AppDimens.googleOuter, clockwise: false),
    );
    fill(
      BrandColors.googleRed,
      Path()
        ..moveTo(12, 6)
        ..relativeCubicTo(1.5, 0, 2.8, 0.5, 3.8, 1.5)
        ..relativeLineTo(2.9, -2.9)
        ..arcToPoint(const Offset(3.1, 7.5), radius: AppDimens.googleOuter, clockwise: false)
        ..lineTo(6.4, 10)
        ..cubicTo(7.2, 7.8, 9.4, 6, 12, 6),
    );
  }

  @override
  bool shouldRepaint(_GooglePainter oldDelegate) => false;
}

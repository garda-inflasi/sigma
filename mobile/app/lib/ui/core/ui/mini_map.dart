import 'dart:math';

import 'package:flutter/material.dart';

import '../themes/app_colors.dart';
import '../themes/app_dimens.dart';
import '../themes/app_text_styles.dart';
import 'layout.dart';
import 'motion.dart';

/// Position relative to the market, in metres.
class MapPosition {
  const MapPosition({required this.east, required this.north, required this.isInside});

  final double east;
  final double north;
  final bool isInside;
}

/// Schematic, not a real map: works offline and sends no position to a map service. Its scale follows the radius.
class MiniMap extends StatelessWidget {
  const MiniMap({
    super.key,
    required this.radiusMeters,
    required this.semanticLabel,
    this.position,
    this.isSearching = false,
    this.height = 180,
  });

  static const _radiusPixels = 102.0;
  static const _edge = 16.0;

  final double radiusMeters;
  final MapPosition? position;
  final bool isSearching;
  final String semanticLabel;
  final double height;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final position = this.position;
    return Semantics(
      label: semanticLabel,
      excludeSemantics: true,
      child: ClipRRect(
        borderRadius: AppDimens.radiusList,
        child: SizedBox(
          height: height,
          child: LayoutBuilder(
            builder: (_, constraints) {
              final center = Offset(constraints.maxWidth / 2, height / 2);
              final scale = _radiusPixels / max(radiusMeters, 1);
              // A point outside the frame waits at its edge.
              final offset = position == null
                  ? null
                  : Offset(
                      (position.east * scale).clamp(_edge - center.dx, center.dx - _edge),
                      (-position.north * scale).clamp(_edge - center.dy, center.dy - _edge),
                    );
              final isLabelCovered =
                  offset != null && offset.dx.abs() < 80 && offset.dy > 0 && offset.dy < 34;
              return Stack(
                children: [
                  Positioned.fill(child: CustomPaint(painter: _GroundPainter(colors, _radiusPixels))),
                  if (!isSearching)
                    Positioned(
                      left: 0,
                      right: 0,
                      top: isLabelCovered ? center.dy - 26 : center.dy + 9,
                      child: Text(
                        'Titik pusat pasar',
                        textAlign: TextAlign.center,
                        textScaler: TextScaler.noScaling,
                        style: context.textStyles.caption.semiBold.sized(11).colored(colors.accentInk),
                      ),
                    ),
                  if (offset != null)
                    Positioned(
                      left: center.dx + offset.dx - 9,
                      top: center.dy + offset.dy - 9,
                      child: Container(
                        width: 18,
                        height: 18,
                        alignment: Alignment.center,
                        decoration: BoxDecoration(color: colors.surface, shape: BoxShape.circle),
                        child: LiveDot(
                          size: 12,
                          isLive: true,
                          color: position!.isInside ? colors.map.inside : colors.map.outside,
                        ),
                      ),
                    ),
                  if (isSearching)
                    Positioned.fill(
                      child: ColoredBox(
                        color: colors.map.veil,
                        child: Center(
                          child: Text(
                            'Mencari titik GPS…',
                            style: context.textStyles.body.medium.sized(13).colored(colors.textMedium),
                          ),
                        ),
                      ),
                    ),
                ],
              );
            },
          ),
        ),
      ),
    );
  }
}

class _GroundPainter extends CustomPainter {
  const _GroundPainter(this.colors, this.radius);

  final AppColors colors;
  final double radius;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.drawRect(Offset.zero & size, Paint()..color = colors.map.ground);
    final grid = Paint()..color = colors.map.grid;
    for (var x = 24.0; x < size.width; x += 24) {
      canvas.drawLine(Offset(x, 0), Offset(x, size.height), grid);
    }
    for (var y = 24.0; y < size.height; y += 24) {
      canvas.drawLine(Offset(0, y), Offset(size.width, y), grid);
    }
    final road = Paint()
      ..color = colors.map.road
      ..strokeWidth = 12;
    canvas
      ..drawLine(Offset(-10, size.height * 0.72), Offset(size.width + 10, size.height * 0.38), road)
      ..drawLine(Offset(size.width * 0.3, -10), Offset(size.width * 0.42, size.height + 10), road);
    final center = size.center(Offset.zero);
    canvas.drawCircle(center, radius, Paint()..color = colors.map.area);
    paintDashed(canvas, Path()..addOval(Rect.fromCircle(center: center, radius: radius)), colors.accent, 1.5);
    canvas
      ..drawCircle(center, 7, Paint()..color = colors.surface)
      ..drawCircle(center, 5, Paint()..color = colors.accentInk);
  }

  @override
  bool shouldRepaint(_GroundPainter oldDelegate) =>
      colors != oldDelegate.colors || radius != oldDelegate.radius;
}

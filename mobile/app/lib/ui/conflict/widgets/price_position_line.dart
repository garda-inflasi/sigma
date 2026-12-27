import 'dart:math';

import 'package:flutter/material.dart';

import '../../core/formatters.dart';
import '../../core/themes/app_colors.dart';
import '../../core/themes/app_dimens.dart';
import '../../core/themes/app_text_styles.dart';

/// Where the prices lie next to each other. Without a median, its marker and its legend are left out.
class PricePositionLine extends StatelessWidget {
  const PricePositionLine({super.key, required this.mine, required this.other, this.median});

  final int mine;
  final int other;
  final int? median;

  /// From 0 to 1 along the line, which runs from 92% of the lowest to 106% of the highest price.
  static double position(int price, Iterable<int> prices) {
    final start = prices.reduce(min) * 0.92;
    final end = prices.reduce(max) * 1.06;
    return end <= start ? 0.5 : (price - start) / (end - start);
  }

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final median = this.median;
    final prices = [mine, other, ?median];
    final direction = mine == other
        ? 'sama dengan'
        : '${formatRupiah((mine - other).abs())} ${mine > other ? 'di atas' : 'di bawah'}';
    Widget marker(int price, double width, Widget child) => Align(
      alignment: Alignment(position(price, prices) * 2 - 1, 0),
      child: SizedBox(width: width, child: child),
    );
    final medianMark = Container(width: 2, height: 18, color: colors.textMuted);
    final otherMark = _Dot(size: 14, color: colors.surface, border: colors.textMedium, borderWidth: 3);
    return Semantics(
      container: true,
      label:
          'Harga saya $direction pembanding'
          '${median == null ? '' : ', median ${formatRupiah(median)}'}',
      excludeSemantics: true,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: AppDimens.space2,
        children: [
          SizedBox(
            height: 28,
            child: Stack(
              alignment: Alignment.center,
              children: [
                Container(
                  height: 6,
                  decoration: BoxDecoration(color: colors.track, borderRadius: AppDimens.radiusFull),
                ),
                if (median != null) marker(median, 2, medianMark),
                marker(other, 14, otherMark),
                marker(
                  mine,
                  16,
                  _Dot(size: 16, color: colors.accent, border: colors.surface, borderWidth: 2),
                ),
              ],
            ),
          ),
          Wrap(
            spacing: AppDimens.cardGap,
            children: [
              _Legend('Saya', _Dot(size: 9, color: colors.accent)),
              _Legend(
                'Pembanding',
                _Dot(size: 9, color: colors.surface, border: colors.textMedium, borderWidth: 2),
              ),
              if (median != null) _Legend('Median', Container(width: 2, height: 12, color: colors.textMuted)),
            ],
          ),
        ],
      ),
    );
  }
}

class _Dot extends StatelessWidget {
  const _Dot({required this.size, required this.color, this.border, this.borderWidth = 0});

  final double size;
  final Color color;
  final Color? border;
  final double borderWidth;

  @override
  Widget build(BuildContext context) => Container(
    width: size,
    height: size,
    decoration: BoxDecoration(
      color: color,
      shape: BoxShape.circle,
      border: border == null ? null : Border.all(color: border!, width: borderWidth),
    ),
  );
}

class _Legend extends StatelessWidget {
  const _Legend(this.label, this.mark);

  final String label;
  final Widget mark;

  @override
  Widget build(BuildContext context) => Row(
    mainAxisSize: MainAxisSize.min,
    spacing: 6,
    children: [
      mark,
      Text(label, style: context.textStyles.caption),
    ],
  );
}

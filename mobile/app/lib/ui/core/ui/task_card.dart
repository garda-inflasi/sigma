import 'package:flutter/material.dart';

import '../themes/app_colors.dart';
import '../themes/app_dimens.dart';
import '../themes/app_text_styles.dart';
import '../themes/app_tones.dart';
import 'layout.dart';
import 'pills.dart';
import 'pressable.dart';
import 'progress.dart';

class TaskCard extends StatelessWidget {
  const TaskCard({
    super.key,
    required this.marketName,
    required this.detail,
    required this.statusLabel,
    required this.tone,
    required this.done,
    required this.total,
    required this.dueLabel,
    required this.onPressed,
    this.isLate = false,
  });

  final String marketName;

  /// E.g. "BNA-PNY · Harga eceran".
  final String detail;
  final String statusLabel;
  final Tone tone;
  final int done;
  final int total;
  final String dueLabel;
  final bool isLate;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final small = context.textStyles.body.sized(13).colored(colors.textMuted);
    return Pressable(
      onPressed: onPressed,
      semanticLabel:
          '$marketName, ${statusLabel.toLowerCase()}, $done dari $total komoditas, ${dueLabel.toLowerCase()}',
      child: GlCard(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          mainAxisSize: MainAxisSize.min,
          spacing: AppDimens.space3,
          children: [
            Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    spacing: 2,
                    children: [
                      Text(marketName, style: context.textStyles.cardTitle),
                      Text(detail, style: context.textStyles.code),
                    ],
                  ),
                ),
                const SizedBox(width: AppDimens.space2),
                StatusPill(label: statusLabel, tone: tone),
              ],
            ),
            ProgressBar(value: total == 0 ? 0 : done / total, color: tone.dot),
            Row(
              children: [
                Expanded(
                  child: Text.rich(
                    TextSpan(
                      children: [
                        TextSpan(text: '$done/$total', style: small.semiBold.colored(colors.text)),
                        const TextSpan(text: ' komoditas'),
                      ],
                    ),
                    style: small,
                  ),
                ),
                Expanded(
                  child: Text(
                    dueLabel,
                    textAlign: TextAlign.end,
                    style: isLate ? small.colored(colors.dangerInk) : small,
                  ),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}

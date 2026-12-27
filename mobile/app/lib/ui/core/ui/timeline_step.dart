import 'package:flutter/material.dart';

import '../themes/app_colors.dart';
import '../themes/app_dimens.dart';
import '../themes/app_text_styles.dart';
import '../themes/app_tones.dart';

enum TimelineState { done, current, failed, upcoming }

/// One step of "Perjalanan data". The line below it is hidden on the last step.
class TimelineStep extends StatelessWidget {
  const TimelineStep({
    super.key,
    required this.title,
    required this.state,
    this.description,
    this.isLast = false,
  });

  final String title;
  final String? description;
  final TimelineState state;
  final bool isLast;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final tones = context.tones;
    final (dot, ink) = switch (state) {
      TimelineState.done => (tones.accent.dot, colors.text),
      TimelineState.current => (tones.warning.dot, colors.text),
      TimelineState.failed => (tones.danger.dot, tones.danger.ink),
      TimelineState.upcoming => (colors.fieldBorder, colors.textMuted),
    };
    return IntrinsicHeight(
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Column(
            children: [
              const SizedBox(height: 3),
              Container(
                width: 12,
                height: 12,
                decoration: BoxDecoration(color: dot, shape: BoxShape.circle),
              ),
              if (!isLast)
                Expanded(
                  child: Container(
                    width: 2,
                    margin: const EdgeInsets.only(top: 3),
                    color: state == TimelineState.done ? tones.accent.border : colors.border,
                  ),
                ),
            ],
          ),
          const SizedBox(width: AppDimens.space3),
          Expanded(
            child: Padding(
              padding: EdgeInsets.only(bottom: isLast ? 0 : AppDimens.cardGap),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(title, style: context.textStyles.body.medium.colored(ink)),
                  if (description != null) Text(description!, style: context.textStyles.caption),
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }
}

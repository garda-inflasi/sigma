import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../themes/app_colors.dart';
import '../themes/app_dimens.dart';
import '../themes/app_motion.dart';
import '../themes/app_text_styles.dart';
import '../themes/app_tones.dart';

/// Four bars and a word. [score] 0 means nothing was typed.
class PasswordMeter extends StatelessWidget {
  const PasswordMeter({super.key, required this.score}) : assert(score >= 0 && score <= 4);

  final int score;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final tones = context.tones;
    final (String label, Color bar, Color ink) = switch (score) {
      0 => ('Belum diisi', colors.track, colors.textMuted),
      1 => ('Lemah', tones.danger.dot, tones.danger.ink),
      2 => ('Sedang', tones.warning.dot, tones.warning.ink),
      3 => ('Kuat', tones.accent.dot, tones.accent.ink),
      _ => ('Sangat kuat', tones.success.dot, tones.success.ink),
    };
    return Semantics(
      label: 'Kekuatan kata sandi: $label',
      excludeSemantics: true,
      child: Row(
        children: [
          for (var index = 0; index < 4; index++) ...[
            Expanded(
              child: AnimatedContainer(
                duration: AppMotion.of(context).colorChange,
                height: 5,
                decoration: BoxDecoration(
                  color: index < score ? bar : colors.disabled,
                  borderRadius: AppDimens.radiusFull,
                ),
              ),
            ),
            const SizedBox(width: 6),
          ],
          SizedBox(
            width: 78,
            child: Text(
              label,
              textAlign: TextAlign.end,
              style: context.textStyles.caption.semiBold.colored(ink),
            ),
          ),
        ],
      ),
    );
  }
}

/// One rule of a new password, ticked while typing.
class RequirementRow extends StatelessWidget {
  const RequirementRow({super.key, required this.label, required this.isMet});

  final String label;
  final bool isMet;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final tone = context.tones.success;
    return Semantics(
      label: '$label, ${isMet ? 'terpenuhi' : 'belum terpenuhi'}',
      excludeSemantics: true,
      child: Row(
        children: [
          AnimatedContainer(
            duration: AppMotion.of(context).colorChange,
            width: 20,
            height: 20,
            decoration: BoxDecoration(color: isMet ? tone.dot : colors.disabled, shape: BoxShape.circle),
            child: Icon(LucideIcons.check, size: 12, color: isMet ? colors.surface : colors.textMuted),
          ),
          const SizedBox(width: 10),
          Expanded(
            child: Text(
              label,
              style: context.textStyles.body.sized(13).colored(isMet ? tone.ink : colors.textMuted),
            ),
          ),
        ],
      ),
    );
  }
}

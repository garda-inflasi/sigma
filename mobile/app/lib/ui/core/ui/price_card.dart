import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../themes/app_colors.dart';
import '../themes/app_dimens.dart';
import '../themes/app_motion.dart';
import '../themes/app_text_styles.dart';
import '../themes/app_tones.dart';
import 'gl_button.dart';
import 'layout.dart';
import 'motion.dart';

/// The line under the price: a median with a verdict, or only [label].
class MedianLine {
  const MedianLine({required this.label, this.value, this.verdict, this.tone});

  final String label;
  final String? value;

  /// E.g. "+8,8% · Naik tajam".
  final String? verdict;

  /// Null keeps the line neutral.
  final Tone? tone;
}

class PriceNote {
  const PriceNote(this.text, {this.isWarning = false});

  final String text;
  final bool isWarning;
}

class PriceCard extends StatelessWidget {
  const PriceCard({
    super.key,
    required this.commodityName,
    required this.commodityDetail,
    required this.price,
    required this.median,
    required this.onChangeCommodity,
    this.note,
    this.shakeCount = 0,
    this.isCompact = false,
  });

  final String commodityName;

  /// E.g. "CBM-KRT · per kg".
  final String commodityDetail;

  /// Formatted, e.g. "68.000". Empty shows a faint zero.
  final String price;
  final MedianLine median;
  final PriceNote? note;
  final VoidCallback onChangeCommodity;
  final int shakeCount;
  final bool isCompact;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final styles = context.textStyles;
    final note = this.note;
    final priceStyle = isCompact ? styles.price.sized(32) : styles.price;
    return Shake(
      count: shakeCount,
      child: GlCard(
        shadow: AppDimens.heroShadow,
        // The 48 dp touch area of "Ganti" is taken from the padding around it.
        padding: EdgeInsets.fromLTRB(15, isCompact ? 6 : 10, 15, isCompact ? 9 : 13),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          mainAxisSize: MainAxisSize.min,
          children: [
            Row(
              children: [
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        commodityName,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: styles.cardTitle.copyWith(height: 21 / 16),
                      ),
                      Text(commodityDetail, maxLines: 1, overflow: TextOverflow.ellipsis, style: styles.code),
                    ],
                  ),
                ),
                const SizedBox(width: 10),
                GlButton(
                  label: 'Ganti',
                  semanticLabel: 'Ganti komoditas, sekarang $commodityName',
                  onPressed: onChangeCommodity,
                  variant: GlButtonVariant.secondary,
                  size: GlButtonSize.compact,
                  trailingIcon: LucideIcons.chevronDown,
                  isExpanded: false,
                ),
              ],
            ),
            SizedBox(height: isCompact ? 2 : 4),
            Semantics(
              label: price.isEmpty ? 'Harga belum diisi' : 'Harga Rp $price',
              excludeSemantics: true,
              child: MediaQuery.withNoTextScaling(
                child: FittedBox(
                  alignment: Alignment.centerLeft,
                  fit: BoxFit.scaleDown,
                  child: Row(
                    children: [
                      Text.rich(
                        TextSpan(
                          children: [
                            TextSpan(
                              text: 'Rp',
                              style: styles.price.sized(20).bold.colored(colors.textMuted),
                            ),
                            const WidgetSpan(child: SizedBox(width: 6)),
                            TextSpan(
                              text: price.isEmpty ? '0' : price,
                              style: price.isEmpty ? priceStyle.colored(colors.textMuted) : priceStyle,
                            ),
                          ],
                        ),
                      ),
                      const SizedBox(width: 6),
                      Caret(height: isCompact ? 26 : 32),
                    ],
                  ),
                ),
              ),
            ),
            SizedBox(height: isCompact ? 6 : 8),
            _MedianRow(median),
            if (note != null) ...[SizedBox(height: isCompact ? 6 : 8), _NoteRow(note)],
          ],
        ),
      ),
    );
  }
}

class _MedianRow extends StatelessWidget {
  const _MedianRow(this.median);

  final MedianLine median;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final style = context.textStyles.body.sized(13);
    final tone = median.tone;
    return AnimatedContainer(
      duration: AppMotion.of(context).colorChange,
      padding: const EdgeInsets.symmetric(horizontal: AppDimens.space3, vertical: 7),
      decoration: BoxDecoration(color: tone?.soft ?? colors.fill, borderRadius: AppDimens.radiusSmall),
      child: Row(
        children: [
          Expanded(
            child: Text.rich(
              TextSpan(
                text: median.label,
                children: [
                  if (median.value != null) TextSpan(text: ' ${median.value}', style: style.semiBold),
                ],
              ),
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: style.colored(colors.textMedium),
            ),
          ),
          if (median.verdict != null) ...[
            const SizedBox(width: AppDimens.space2),
            Text(median.verdict!, style: style.bold.colored(tone?.ink ?? colors.textMedium)),
          ],
        ],
      ),
    );
  }
}

class _NoteRow extends StatelessWidget {
  const _NoteRow(this.note);

  final PriceNote note;

  @override
  Widget build(BuildContext context) {
    final ink = note.isWarning ? context.tones.warning.ink : context.colors.accentInk;
    return Row(
      children: [
        Icon(note.isWarning ? LucideIcons.triangleAlert : LucideIcons.history, size: 14, color: ink),
        const SizedBox(width: 6),
        Expanded(
          // Always one line: the keypad below has no room to move.
          child: FittedBox(
            alignment: Alignment.centerLeft,
            fit: BoxFit.scaleDown,
            child: Text(note.text, maxLines: 1, style: context.textStyles.caption.colored(ink)),
          ),
        ),
      ],
    );
  }
}

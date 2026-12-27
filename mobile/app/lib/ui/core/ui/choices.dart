import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../themes/app_colors.dart';
import '../themes/app_dimens.dart';
import '../themes/app_motion.dart';
import '../themes/app_text_styles.dart';
import 'pressable.dart';
import 'sliding.dart';

/// Two or three choices with a white pill that slides to the selected one.
class GlSegmented extends StatelessWidget {
  const GlSegmented({
    super.key,
    required this.labels,
    this.counts,
    required this.selectedIndex,
    required this.onSelected,
  });

  static const _padding = 4.0;

  final List<String> labels;

  /// Muted, behind each label.
  final List<String>? counts;
  final int selectedIndex;
  final ValueChanged<int> onSelected;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    return Container(
      constraints: const BoxConstraints(minHeight: 48),
      padding: const EdgeInsets.symmetric(horizontal: _padding),
      decoration: BoxDecoration(color: colors.segment, borderRadius: AppDimens.radiusMedium),
      child: LayoutBuilder(
        builder: (_, constraints) {
          final width = constraints.maxWidth / labels.length;
          return Stack(
            children: [
              Positioned(
                top: _padding,
                bottom: _padding,
                left: 0,
                width: width,
                child: SpringPosition(
                  position: selectedIndex.toDouble(),
                  builder: (position, child) =>
                      Transform.translate(offset: Offset(position * width, 0), child: child),
                  child: DecoratedBox(
                    decoration: BoxDecoration(
                      color: colors.surface,
                      borderRadius: AppDimens.radiusSmall,
                      boxShadow: AppDimens.cardShadow,
                    ),
                  ),
                ),
              ),
              Row(
                children: [
                  for (final (index, label) in labels.indexed)
                    Expanded(
                      child: Pressable(
                        onPressed: () => onSelected(index),
                        isSelected: index == selectedIndex,
                        child: SizedBox(
                          width: double.infinity,
                          child: Text.rich(
                            TextSpan(
                              text: label,
                              children: [
                                if (counts case final counts?)
                                  TextSpan(
                                    text: ' ${counts[index]}',
                                    style: context.textStyles.caption.medium.sized(11),
                                  ),
                              ],
                            ),
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            textAlign: TextAlign.center,
                            style: context.textStyles.body.semiBold
                                .sized(13)
                                .colored(index == selectedIndex ? colors.text : colors.textMedium),
                          ),
                        ),
                      ),
                    ),
                ],
              ),
            ],
          );
        },
      ),
    );
  }
}

/// Switch without its own label: the row around it is tapped and read out. See [GlSwitchRow].
class GlSwitch extends StatelessWidget {
  const GlSwitch({super.key, required this.isOn, this.isLocked = false});

  final bool isOn;
  final bool isLocked;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final motion = AppMotion.of(context);
    return Opacity(
      opacity: isLocked ? 0.55 : 1,
      child: AnimatedContainer(
        duration: motion.knob,
        width: 48,
        height: 28,
        padding: const EdgeInsets.all(3),
        decoration: BoxDecoration(
          color: isOn ? colors.accent : colors.fieldBorder,
          borderRadius: AppDimens.radiusFull,
        ),
        child: AnimatedAlign(
          duration: motion.knob,
          curve: AppMotion.pop,
          alignment: isOn ? Alignment.centerRight : Alignment.centerLeft,
          child: DecoratedBox(
            decoration: BoxDecoration(
              color: colors.surface,
              shape: BoxShape.circle,
              boxShadow: AppDimens.cardShadow,
            ),
            child: const SizedBox.square(dimension: 22),
          ),
        ),
      ),
    );
  }
}

class GlSwitchRow extends StatelessWidget {
  const GlSwitchRow({
    super.key,
    required this.title,
    required this.isOn,
    required this.onChanged,
    this.description,
  });

  final String title;
  final String? description;
  final bool isOn;

  /// Null locks the switch.
  final ValueChanged<bool>? onChanged;

  @override
  Widget build(BuildContext context) => MergeSemantics(
    child: Semantics(
      toggled: isOn,
      child: Pressable(
        onPressed: onChanged == null ? null : () => onChanged!(!isOn),
        isButton: false,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: AppDimens.space4, vertical: 14),
          child: Row(
            children: [
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(title, style: context.textStyles.body.medium),
                    if (description != null) Text(description!, style: context.textStyles.caption),
                  ],
                ),
              ),
              const SizedBox(width: AppDimens.space3),
              GlSwitch(isOn: isOn, isLocked: onChanged == null),
            ],
          ),
        ),
      ),
    ),
  );
}

class GlRadio extends StatelessWidget {
  const GlRadio({super.key, required this.isSelected});

  final bool isSelected;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final motion = AppMotion.of(context);
    return AnimatedContainer(
      duration: motion.knob,
      width: 20,
      height: 20,
      decoration: BoxDecoration(
        shape: BoxShape.circle,
        border: Border.all(
          width: isSelected ? 2 : 1.5,
          color: isSelected ? colors.accent : colors.fieldBorder,
        ),
      ),
      child: Center(
        child: AnimatedScale(
          duration: motion.knob,
          curve: AppMotion.pop,
          scale: isSelected ? 1 : 0,
          child: DecoratedBox(
            decoration: BoxDecoration(color: colors.accent, shape: BoxShape.circle),
            child: const SizedBox.square(dimension: 10),
          ),
        ),
      ),
    );
  }
}

class GlCheckboxRow extends StatelessWidget {
  const GlCheckboxRow({super.key, required this.label, required this.isChecked, required this.onChanged});

  final String label;
  final bool isChecked;

  /// Null locks it.
  final ValueChanged<bool>? onChanged;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    return MergeSemantics(
      child: Semantics(
        checked: isChecked,
        child: Pressable(
          onPressed: onChanged == null ? null : () => onChanged!(!isChecked),
          isButton: false,
          child: Row(
            children: [
              AnimatedContainer(
                duration: AppMotion.of(context).press,
                width: 20,
                height: 20,
                decoration: BoxDecoration(
                  color: isChecked ? colors.accent : colors.surface,
                  borderRadius: AppDimens.radiusTag,
                  border: Border.all(width: 1.5, color: isChecked ? colors.accent : colors.fieldBorder),
                ),
                child: isChecked ? Icon(LucideIcons.check, size: 14, color: colors.surface) : null,
              ),
              const SizedBox(width: AppDimens.space3),
              Expanded(child: Text(label, style: context.textStyles.body.colored(colors.textMedium))),
            ],
          ),
        ),
      ),
    );
  }
}

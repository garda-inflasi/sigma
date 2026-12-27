import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../themes/app_colors.dart';
import '../themes/app_dimens.dart';
import '../themes/app_text_styles.dart';
import 'gl_bottom_sheet.dart';
import 'gl_button.dart';
import 'layout.dart';
import 'pressable.dart';

/// Floating keypad with the save button. [isCompact] fits short screens.
class PriceKeypad extends StatelessWidget {
  const PriceKeypad({
    super.key,
    required this.onKey,
    required this.onDelete,
    required this.onClear,
    required this.onCollapse,
    required this.saveLabel,
    required this.saveIcon,
    required this.onSave,
    this.isSaving = false,
    this.isCompact = false,
  });

  /// Height without the touch area of the handle above it.
  static double panelHeight({required bool isCompact}) => isCompact ? 273 : 301;

  /// "0" to "9", or "000".
  final ValueChanged<String> onKey;
  final VoidCallback onDelete;

  /// Holding the delete key.
  final VoidCallback onClear;
  final VoidCallback onCollapse;
  final String saveLabel;
  final IconData saveIcon;
  final VoidCallback onSave;
  final bool isSaving;
  final bool isCompact;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final handleHeight = isCompact ? 12.0 : 22.0;
    final gap = isCompact ? 4.0 : 6.0;
    final keyHeight = isCompact ? 44.0 : 46.0;
    // On a short screen Lokasi and Foto end right above the keypad, so the handle cannot reach over them.
    final reachAbove = isCompact ? 0.0 : AppDimens.minTouchTarget - handleHeight - 4;
    const rows = [
      ['1', '2', '3'],
      ['4', '5', '6'],
      ['7', '8', '9'],
      ['000', '0', _deleteKey],
    ];
    return ContentWidth(
      alignment: Alignment.bottomCenter,
      child: Stack(
        alignment: Alignment.topCenter,
        children: [
          Padding(
            padding: EdgeInsets.only(top: reachAbove),
            child: Container(
              padding: const EdgeInsets.fromLTRB(9, 4, 9, 9),
              decoration: BoxDecoration(
                color: colors.surface,
                borderRadius: AppDimens.radiusKeypad,
                border: Border.all(color: colors.border),
                boxShadow: AppDimens.floatingShadow,
              ),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  SizedBox(height: handleHeight + gap / 2),
                  // The gaps belong to the keys, so every key is at least 48 dp to touch.
                  for (final row in rows)
                    Row(
                      children: [
                        for (final label in row)
                          Expanded(
                            child: _Key(
                              label: label,
                              height: keyHeight,
                              gap: gap,
                              onPressed: label == _deleteKey ? onDelete : () => onKey(label),
                              onLongPress: label == _deleteKey ? onClear : null,
                            ),
                          ),
                      ],
                    ),
                  SizedBox(height: gap / 2),
                  SizedBox(
                    height: 50,
                    child: GlButton(
                      label: saveLabel,
                      leading: Icon(saveIcon),
                      onPressed: onSave,
                      isBusy: isSaving,
                    ),
                  ),
                ],
              ),
            ),
          ),
          Semantics(
            button: true,
            label: 'Ciutkan keypad',
            child: GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: onCollapse,
              onVerticalDragEnd: (details) {
                if ((details.primaryVelocity ?? 0) > 0) onCollapse();
              },
              child: SizedBox(
                width: 96,
                height: reachAbove + 4 + handleHeight,
                child: Align(
                  alignment: Alignment.bottomCenter,
                  child: Padding(
                    padding: EdgeInsets.only(bottom: (handleHeight - 4) / 2),
                    child: const HandleBar(width: 36, height: 4),
                  ),
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

const _deleteKey = 'delete';

class _Key extends StatelessWidget {
  const _Key({
    required this.label,
    required this.height,
    required this.gap,
    required this.onPressed,
    required this.onLongPress,
  });

  final String label;
  final double height;
  final double gap;
  final VoidCallback onPressed;
  final VoidCallback? onLongPress;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final isSpecial = label == _deleteKey || label == '000';
    return Pressable(
      onPressed: onPressed,
      onLongPress: onLongPress,
      semanticLabel: switch (label) {
        _deleteKey => 'Hapus angka',
        '000' => 'Tiga nol',
        _ => label,
      },
      minTouchHeight: height + gap,
      child: Container(
        height: height,
        margin: EdgeInsets.symmetric(horizontal: gap / 2),
        alignment: Alignment.center,
        decoration: BoxDecoration(
          color: isSpecial ? colors.track : colors.surface,
          borderRadius: AppDimens.radiusField,
        ),
        child: label == _deleteKey
            ? Icon(LucideIcons.delete, size: 22, color: colors.text)
            : Text(label, style: context.textStyles.keypadDigit, textScaler: TextScaler.noScaling),
      ),
    );
  }
}

/// Opens the keypad again after it was collapsed.
class KeypadPill extends StatelessWidget {
  const KeypadPill({super.key, required this.onPressed});

  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    return Pressable(
      onPressed: onPressed,
      semanticLabel: 'Buka keypad',
      child: Container(
        height: 56,
        padding: const EdgeInsets.fromLTRB(14, 0, 18, 0),
        decoration: BoxDecoration(
          color: colors.primary,
          borderRadius: AppDimens.radiusFull,
          boxShadow: AppDimens.floatingShadow,
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(LucideIcons.grip, size: 22, color: colors.accentOnPrimary),
            const SizedBox(width: 10),
            Text('Keypad', style: context.textStyles.button.colored(colors.onPrimary)),
          ],
        ),
      ),
    );
  }
}

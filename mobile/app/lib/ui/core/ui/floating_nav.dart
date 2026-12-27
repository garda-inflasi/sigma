import 'package:flutter/material.dart';

import '../themes/app_colors.dart';
import '../themes/app_dimens.dart';
import '../themes/app_text_styles.dart';
import 'layout.dart';
import 'motion.dart';
import 'sliding.dart';

class NavItem {
  const NavItem({required this.icon, required this.label, this.badge = 0});

  final IconData icon;
  final String label;

  /// Hidden at zero, "99+" above 99.
  final int badge;
}

class FloatingNav extends StatelessWidget {
  const FloatingNav({super.key, required this.items, required this.selectedIndex, required this.onSelected});

  static const _padding = 6.0;
  static const _gap = 4.0;

  final List<NavItem> items;
  final int selectedIndex;
  final ValueChanged<int> onSelected;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    return ContentWidth(
      alignment: Alignment.bottomCenter,
      child: Container(
        height: AppDimens.navHeight,
        padding: const EdgeInsets.all(_padding - 1),
        decoration: BoxDecoration(
          color: colors.surface,
          borderRadius: AppDimens.radiusLarge,
          border: Border.all(color: colors.border),
          boxShadow: AppDimens.floatingShadow,
        ),
        child: LayoutBuilder(
          builder: (_, constraints) {
            final itemWidth = (constraints.maxWidth - _gap * (items.length - 1)) / items.length;
            return Stack(
              children: [
                SpringPosition(
                  position: selectedIndex.toDouble(),
                  builder: (position, child) =>
                      Transform.translate(offset: Offset(position * (itemWidth + _gap), 0), child: child),
                  child: SizedBox(
                    width: itemWidth,
                    height: double.infinity,
                    child: DecoratedBox(
                      decoration: BoxDecoration(color: colors.primary, borderRadius: AppDimens.radiusList),
                    ),
                  ),
                ),
                Row(
                  spacing: _gap,
                  children: [
                    for (final (index, item) in items.indexed)
                      Expanded(
                        child: _NavButton(
                          item: item,
                          isSelected: index == selectedIndex,
                          onPressed: () => onSelected(index),
                        ),
                      ),
                  ],
                ),
              ],
            );
          },
        ),
      ),
    );
  }
}

class _NavButton extends StatelessWidget {
  const _NavButton({required this.item, required this.isSelected, required this.onPressed});

  final NavItem item;
  final bool isSelected;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final ink = isSelected ? colors.onPrimary : colors.textMuted;
    final badge = item.badge > 99 ? '99+' : '${item.badge}';
    return Semantics(
      button: true,
      selected: isSelected,
      label: item.badge == 0 ? item.label : '${item.label}, $badge belum terkirim',
      excludeSemantics: true,
      onTap: onPressed,
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: onPressed,
        child: SizedBox.expand(
          child: Column(
            mainAxisAlignment: MainAxisAlignment.center,
            spacing: 2,
            children: [
              Stack(
                clipBehavior: Clip.none,
                children: [
                  Icon(item.icon, size: 20, color: ink),
                  if (item.badge > 0)
                    Positioned(
                      left: 16,
                      top: -9,
                      child: PopIn(key: const ValueKey('badge'), child: _Badge(badge)),
                    ),
                ],
              ),
              Text(
                item.label,
                maxLines: 1,
                style: context.textStyles.tabLabel.colored(ink),
                textScaler: MediaQuery.textScalerOf(context).clamp(maxScaleFactor: 1.3),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _Badge extends StatelessWidget {
  const _Badge(this.label);

  final String label;

  @override
  Widget build(BuildContext context) => Container(
    height: 18,
    constraints: const BoxConstraints(minWidth: 18),
    padding: const EdgeInsets.symmetric(horizontal: 5),
    alignment: Alignment.center,
    decoration: BoxDecoration(color: context.colors.badge, borderRadius: AppDimens.radiusFull),
    child: Text(
      label,
      textScaler: TextScaler.noScaling,
      style: context.textStyles.caption.bold.copyWith(fontSize: 11, height: 1, color: context.colors.primary),
    ),
  );
}

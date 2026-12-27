import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/formatters.dart';
import '../../core/themes/app_colors.dart';
import '../../core/themes/app_dimens.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/ui/gl_bottom_sheet.dart';
import '../../core/ui/layout.dart';
import '../../core/ui/pills.dart';
import '../../core/ui/pressable.dart';
import '../../core/ui/states.dart';
import '../view_models/price_entry_viewmodel.dart';

Future<void> showCommoditySheet(BuildContext context) =>
    showGlBottomSheet(context, label: 'Pilih komoditas', builder: (_) => const CommoditySheet());

class CommoditySheet extends ConsumerWidget {
  const CommoditySheet({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final state = ref.watch(priceEntryViewModelProvider);
    final viewModel = ref.read(priceEntryViewModelProvider.notifier);
    return GlBottomSheet(
      pinned: [
        Semantics(header: true, child: Text('Pilih komoditas', style: context.textStyles.sheetTitle)),
        if (state.markets.isNotEmpty)
          SingleChildScrollView(
            scrollDirection: Axis.horizontal,
            clipBehavior: Clip.none,
            child: Row(
              spacing: AppDimens.space2,
              children: [
                for (final choice in state.markets)
                  GlChip(
                    label: choice.market.name.replaceFirst('Pasar ', ''),
                    isSelected: choice.market.id == state.market?.id && choice.task?.id == state.task?.id,
                    height: 34,
                    onPressed: () => viewModel.selectMarket(choice),
                  ),
              ],
            ),
          ),
      ],
      children: [
        if (state.commodities.isEmpty)
          const EmptyState(title: 'Data pasar belum diunduh. Sambungkan ke internet sekali.')
        else
          GlListCard(
            children: [
              for (final choice in state.commodities)
                _CommodityRow(
                  choice: choice,
                  isSelected: choice.commodity.id == state.commodityId,
                  onPressed: () {
                    viewModel.selectCommodity(choice.commodity.id);
                    Navigator.pop(context);
                  },
                ),
            ],
          ),
      ],
    );
  }
}

class _CommodityRow extends StatelessWidget {
  const _CommodityRow({required this.choice, required this.isSelected, required this.onPressed});

  final CommodityChoice choice;
  final bool isSelected;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final style = context.textStyles.body.sized(13);
    final price = choice.price;
    final (label, labelStyle) = isSelected
        ? ('Dipilih', style.semiBold.colored(colors.accentInk))
        : choice.isRejected
        ? ('Ditolak', style.semiBold.colored(colors.dangerInk))
        : price != null
        ? (formatRupiah(price), style.semiBold)
        : choice.isRecorded
        ? ('Terisi', style.semiBold)
        : ('Belum', style.colored(colors.textMuted));
    return Pressable(
      onPressed: onPressed,
      isSelected: isSelected,
      semanticLabel: '${choice.commodity.name}, $label',
      child: ColoredBox(
        color: isSelected ? colors.accentSoft : colors.surface,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: AppDimens.cardGap, vertical: 9),
          child: Row(
            children: [
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(choice.commodity.name, style: context.textStyles.body.medium),
                    Text(
                      '${choice.commodity.id} · per ${choice.commodity.unit}',
                      style: context.textStyles.code.sized(11),
                    ),
                  ],
                ),
              ),
              const SizedBox(width: AppDimens.space3),
              Text(label, style: labelStyle),
            ],
          ),
        ),
      ),
    );
  }
}

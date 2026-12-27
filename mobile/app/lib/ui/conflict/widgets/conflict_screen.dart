import 'package:clock/clock.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../../../domain/models/price_entry.dart';
import '../../../routing/routes.dart';
import '../../core/formatters.dart';
import '../../core/themes/app_colors.dart';
import '../../core/themes/app_dimens.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/themes/app_tones.dart';
import '../../core/ui/gl_button.dart';
import '../../core/ui/gl_text_field.dart';
import '../../core/ui/gl_toast.dart';
import '../../core/ui/layout.dart';
import '../../core/ui/page_header.dart';
import '../../core/ui/states.dart';
import '../view_models/conflict_viewmodel.dart';
import 'price_position_line.dart';

/// Two officers, two prices. Nothing is chosen for the officer beforehand.
class ConflictScreen extends ConsumerStatefulWidget {
  const ConflictScreen({super.key, this.localId});

  final String? localId;

  @override
  ConsumerState<ConflictScreen> createState() => _ConflictScreenState();
}

class _ConflictScreenState extends ConsumerState<ConflictScreen> {
  static const _longestNote = 500;
  static const _counterFrom = 400;

  final _note = TextEditingController();
  bool _isBusy = false;

  @override
  void dispose() {
    _note.dispose();
    super.dispose();
  }

  Future<void> _sendNote() async {
    final toasts = ToastHost.of(context);
    setState(() => _isBusy = true);
    final problem = await ref.read(conflictViewModelProvider(widget.localId).notifier).sendNote(_note.text);
    if (mounted) {
      setState(() => _isBusy = false);
      if (problem == null) _note.clear();
    }
    toasts.show(
      problem ?? 'Dikirim dengan catatan untuk validator',
      kind: problem == null ? ToastKind.success : ToastKind.error,
    );
  }

  void _changePrice(PriceEntry entry) => context.go(
    Routes.priceEntry,
    extra: PriceEntryRequest(
      taskId: entry.taskId,
      marketId: entry.marketId,
      commodityId: entry.commodityId,
      priceType: entry.priceType,
      replaces: entry.localId,
    ),
  );

  @override
  Widget build(BuildContext context) {
    final conflict = ref.watch(conflictViewModelProvider(widget.localId));
    final state = conflict.value;
    // Another conflict took its place: its note starts empty.
    ref.listen(conflictViewModelProvider(widget.localId).select((value) => value.value?.entry.localId), (
      previous,
      next,
    ) {
      if (previous != null && previous != next) _note.clear();
    });
    if (state == null) {
      return PushedPage(
        title: 'Perlu dicek',
        children: [
          if (conflict.isLoading)
            const LoadingCards()
          else
            const EmptyState(
              icon: LucideIcons.check,
              isDone: true,
              title: 'Tidak ada konflik harga. Semua aman.',
            ),
        ],
      );
    }
    final entry = state.entry;
    final acceptsNote = entry.conflict?.acceptsNote ?? true;
    return PushedPage(
      title: 'Perlu dicek',
      trailing: Text('HTTP 409', style: context.textStyles.code),
      footer: ListenableBuilder(
        listenable: _note,
        builder: (context, _) => Column(
          mainAxisSize: MainAxisSize.min,
          spacing: 10,
          children: [
            if (acceptsNote)
              GlButton(
                label: 'Kirim dengan catatan',
                isEnabled: _note.text.trim().isNotEmpty,
                isBusy: _isBusy,
                onPressed: _note.text.trim().isEmpty ? null : _sendNote,
              ),
            GlButton(
              label: 'Ubah harga saya',
              variant: GlButtonVariant.secondary,
              onPressed: _isBusy ? null : () => _changePrice(entry),
            ),
          ],
        ),
      ),
      children: [
        Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: AppDimens.space1,
          children: [
            Semantics(
              header: true,
              child: Text(
                '${entry.commodityName} · ${entry.marketName}',
                style: context.textStyles.sheetTitle,
              ),
            ),
            Text(
              'Dalam rentang ±3 jam, petugas lain sudah mengirim harga berbeda untuk komoditas dan tipe yang sama. '
              'Tinjau sebelum dikirim.',
              style: context.textStyles.body.colored(context.colors.textMedium),
            ),
          ],
        ),
        _Prices(state),
        _Difference(state),
        if (acceptsNote)
          ListenableBuilder(
            listenable: _note,
            builder: (_, _) => GlTextField(
              label: 'Catatan untuk validator',
              controller: _note,
              placeholder: 'Contoh: pedagang grosir baru turun barang, harga eceran naik pagi ini',
              maxLines: 3,
              maxLength: _longestNote,
              helper: _note.text.length >= _counterFrom ? '${_note.text.length}/$_longestNote' : null,
            ),
          ),
      ],
    );
  }
}

class _Prices extends StatelessWidget {
  const _Prices(this.state);

  final ConflictState state;

  @override
  Widget build(BuildContext context) {
    final entry = state.entry;
    final now = clock.now();
    final other = entry.conflict;
    final otherPrice = other?.otherPrice;
    final otherTime = other?.otherRecordedAt;
    final place = switch (state.isInMarketArea) {
      true => ' · di area pasar',
      false => ' · di luar area',
      null => ' · tanpa lokasi',
    };
    return IntrinsicHeight(
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: 10,
        children: [
          Expanded(
            child: _PriceBox(
              label: 'Harga saya',
              price: formatRupiah(entry.price),
              detail: '${formatMoment(entry.recordedAt, now)}$place',
              isMine: true,
            ),
          ),
          Expanded(
            child: _PriceBox(
              label: 'Pembanding',
              price: otherPrice == null ? '–' : formatRupiah(otherPrice),
              detail: otherTime == null ? 'Petugas lain' : '${formatMoment(otherTime, now)} · petugas lain',
            ),
          ),
        ],
      ),
    );
  }
}

class _PriceBox extends StatelessWidget {
  const _PriceBox({required this.label, required this.price, required this.detail, this.isMine = false});

  final String label;
  final String price;
  final String detail;
  final bool isMine;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    return GlCard(
      borderRadius: AppDimens.radiusHeader,
      padding: const EdgeInsets.all(AppDimens.cardGap),
      borderColor: isMine ? colors.accent : null,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: AppDimens.space1,
        children: [
          Text(
            label,
            style: context.textStyles.caption.semiBold.colored(isMine ? colors.accentInk : colors.textMuted),
          ),
          FittedBox(
            fit: BoxFit.scaleDown,
            child: Text(
              price,
              style: context.textStyles.price.sized(24).colored(isMine ? colors.text : colors.textMedium),
            ),
          ),
          Text(detail, style: context.textStyles.caption),
        ],
      ),
    );
  }
}

class _Difference extends StatelessWidget {
  const _Difference(this.state);

  final ConflictState state;

  @override
  Widget build(BuildContext context) {
    final mine = state.entry.price;
    final other = state.entry.conflict?.otherPrice;
    final median = state.median;
    final style = context.textStyles.body.sized(13);
    final difference = other == null || other == 0
        ? null
        : '${mine >= other ? '+' : '−'}${formatRupiah((mine - other).abs())} · '
              '${formatPercent((mine - other) * 100 / other)}';
    Widget row(String label, String value, Color color) => Row(
      children: [
        Expanded(child: Text(label, style: style.colored(context.colors.textMedium))),
        Text(value, style: style.semiBold.colored(color)),
      ],
    );
    return GlCard(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: AppDimens.space2,
        children: [
          if (difference != null) row('Selisih', difference, context.tones.warning.ink),
          if (median != null) row('Median 7 hari', formatRupiah(median), context.colors.text),
          if (other != null) PricePositionLine(mine: mine, other: other, median: median),
        ],
      ),
    );
  }
}

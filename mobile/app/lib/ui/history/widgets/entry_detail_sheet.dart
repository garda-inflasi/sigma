import 'package:clock/clock.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';

import '../../../domain/models/app_failure.dart';
import '../../../domain/models/history.dart';
import '../../../domain/models/location.dart';
import '../../../domain/models/price_entry.dart';
import '../../../routing/routes.dart';
import '../../core/formatters.dart';
import '../../core/themes/app_colors.dart';
import '../../core/themes/app_dimens.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/themes/app_tones.dart';
import '../../core/ui/gl_bottom_sheet.dart';
import '../../core/ui/gl_button.dart';
import '../../core/ui/gl_toast.dart';
import '../../core/ui/layout.dart';
import '../../core/ui/photo_tile.dart';
import '../../core/ui/pills.dart';
import '../../core/ui/states.dart';
import '../../core/ui/text_link.dart';
import '../../core/ui/timeline_step.dart';
import '../../core/view_models/sync_status_viewmodel.dart';
import '../view_models/entry_detail_viewmodel.dart';
import 'history_labels.dart';

/// [context] must stay after the sheet is closed: it is used to go on to Input.
Future<void> showEntryDetailSheet(BuildContext context, EntryKey entryKey) {
  final router = GoRouter.of(context);
  return showGlBottomSheet(
    context,
    label: 'Detail kiriman',
    builder: (_) => EntryDetailSheet(entryKey: entryKey, router: router),
  );
}

class EntryDetailSheet extends ConsumerStatefulWidget {
  const EntryDetailSheet({super.key, required this.entryKey, required this.router});

  final EntryKey entryKey;
  final GoRouter router;

  @override
  ConsumerState<EntryDetailSheet> createState() => _EntryDetailSheetState();
}

class _EntryDetailSheetState extends ConsumerState<EntryDetailSheet> {
  bool _isBusy = false;

  EntryDetailViewModel get _viewModel => ref.read(entryDetailViewModelProvider(widget.entryKey).notifier);

  Future<void> _sendPhoto() async {
    final toasts = ToastHost.of(context);
    setState(() => _isBusy = true);
    final problem = await _viewModel.sendPhoto();
    if (mounted) setState(() => _isBusy = false);
    toasts.show(
      problem ?? 'Foto berhasil diunggah',
      kind: problem == null ? ToastKind.success : ToastKind.dark,
    );
  }

  /// A refused price is recorded as a new entry; the old one stays as it was.
  void _recordAgain(HistoryEntry entry) {
    Navigator.pop(context);
    widget.router.go(Routes.priceEntry, extra: _request(entry));
  }

  Future<void> _change(void Function(String localId) open) async {
    final toasts = ToastHost.of(context);
    setState(() => _isBusy = true);
    try {
      final localId = await _viewModel.bringToPhone();
      if (!mounted) return;
      Navigator.pop(context);
      open(localId);
    } on AppFailure catch (failure) {
      toasts.show(failure.message, kind: ToastKind.error);
    } finally {
      if (mounted) setState(() => _isBusy = false);
    }
  }

  PriceEntryRequest _request(HistoryEntry entry, {String? replaces}) => PriceEntryRequest(
    marketId: entry.marketId,
    commodityId: entry.commodityId,
    priceType: entry.priceType,
    price: entry.price,
    replaces: replaces,
  );

  @override
  Widget build(BuildContext context) {
    final loaded = ref.watch(entryDetailViewModelProvider(widget.entryKey));
    final detail = loaded.value;
    if (detail == null) {
      final error = loaded.isLoading ? null : loaded.error;
      return GlBottomSheet(
        children: [
          if (error == null)
            const LoadingCards(count: 2)
          else
            ErrorCard(
              message: error is AppFailure ? error.message : 'Data tidak ditemukan atau sudah dihapus.',
              requestId: error is AppFailure ? error.requestId : null,
              onRetry: _viewModel.retry,
            ),
        ],
      );
    }
    final entry = detail.entry;
    final fullKey = photoKeyOf(entry, isThumbnail: false);
    final photo = fullKey == null ? null : ref.watch(entryPhotoProvider(fullKey));
    final isOnline = ref.watch(syncStatusProvider.select((status) => status.isOnline));
    final reason = entry.rejectionReason;
    final timeline = timelineOf(detail, isOnline: isOnline, photoBytes: photo?.value?.length);
    final isReturned = entry.serverStatus == ServerStatus.draft;
    return GlBottomSheet(
      footer: [
        if (entry.canSendPhoto)
          GlButton(
            label: _isBusy ? 'Mengunggah foto…' : 'Ulangi upload foto',
            variant: _isBusy ? GlButtonVariant.soft : GlButtonVariant.primary,
            onPressed: _isBusy ? null : _sendPhoto,
          ),
        if (entry.isConflict)
          GlButton(
            label: 'Bandingkan harga',
            isBusy: _isBusy,
            onPressed: () => _change((localId) => widget.router.push(Routes.conflict(localId))),
          )
        else if (entry.isRejected)
          GlButton(label: 'Catat ulang', onPressed: () => _recordAgain(entry))
        else if (isReturned)
          GlButton(
            label: 'Perbaiki harga',
            isBusy: _isBusy,
            onPressed: () => _change(
              (localId) => widget.router.go(Routes.priceEntry, extra: _request(entry, replaces: localId)),
            ),
          ),
      ],
      children: [
        _Photo(entry),
        _Heading(detail),
        if (entry.isRejected && reason != null) _Reason(reason),
        _LocationCard(detail: detail, onOpenMap: _viewModel.openMap),
        Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: 10,
          children: [
            Semantics(header: true, child: Text('Perjalanan data', style: context.textStyles.sectionTitle)),
            Column(
              children: [
                for (final (index, step) in timeline.indexed)
                  TimelineStep(
                    title: step.title,
                    description: step.description,
                    state: step.state,
                    isLast: index == timeline.length - 1,
                  ),
              ],
            ),
          ],
        ),
        Text(
          entry.localId == null ? 'id ${entry.serverId}' : 'localId ${entry.localId}',
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: context.textStyles.code.sized(11),
        ),
      ],
    );
  }
}

class _Photo extends ConsumerWidget {
  const _Photo(this.entry);

  final HistoryEntry entry;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final fullKey = photoKeyOf(entry, isThumbnail: false);
    final smallKey = photoKeyOf(entry, isThumbnail: true);
    final full = fullKey == null ? null : ref.watch(entryPhotoProvider(fullKey));
    final small = smallKey == null ? null : ref.watch(entryPhotoProvider(smallKey)).value;
    final bytes = full?.value;
    final shown = bytes ?? small;
    final colors = context.colors;
    return Stack(
      children: [
        if (shown != null)
          PhotoTile(state: PhotoTileState.ready, image: MemoryImage(shown), height: 230)
        else
          PhotoTile(
            state: PhotoTileState.none,
            name: entry.commodityName,
            message: switch (full) {
              null => entry.canSendPhoto ? 'Foto belum terunggah' : 'Tanpa foto',
              AsyncValue(isLoading: true) => 'Memuat foto…',
              AsyncValue(hasError: true) => 'Foto belum bisa dimuat',
              _ => 'Tanpa foto',
            },
          ),
        Positioned(
          top: 10,
          left: 10,
          child: Container(
            constraints: const BoxConstraints(minHeight: 28),
            padding: const EdgeInsets.symmetric(horizontal: 10, vertical: AppDimens.space1),
            decoration: BoxDecoration(
              color: colors.primary.withValues(alpha: 0.75),
              borderRadius: AppDimens.radiusFull,
            ),
            child: Text(
              bytes == null ? 'Foto bukti' : 'Foto bukti · ${formatMegabytes(bytes.length)}',
              style: context.textStyles.caption.semiBold.colored(colors.onPrimary),
            ),
          ),
        ),
      ],
    );
  }
}

class _Heading extends StatelessWidget {
  const _Heading(this.detail);

  final EntryDetail detail;

  @override
  Widget build(BuildContext context) {
    final entry = detail.entry;
    final (label, tone) = entry.pill(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: AppDimens.space3,
      children: [
        Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: AppDimens.space3,
          children: [
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Semantics(
                    header: true,
                    child: Text(entry.commodityName, style: context.textStyles.sheetTitle),
                  ),
                  Text(
                    '${entry.marketName} · ${formatMoment(entry.recordedAt, clock.now())}',
                    style: context.textStyles.body.sized(13).colored(context.colors.textMuted),
                  ),
                ],
              ),
            ),
            Text(formatRupiah(entry.price), style: context.textStyles.price.sized(22)),
          ],
        ),
        StatusPill(label: label, tone: tone),
      ],
    );
  }
}

class _Reason extends StatelessWidget {
  const _Reason(this.reason);

  final String reason;

  @override
  Widget build(BuildContext context) {
    final tone = context.tones.danger;
    final style = context.textStyles.body.sized(13).colored(tone.ink);
    return GlCard(
      color: tone.soft,
      borderColor: tone.border,
      borderRadius: AppDimens.radiusMedium,
      shadow: const [],
      child: Text.rich(
        TextSpan(
          children: [
            TextSpan(text: 'Alasan penolakan: ', style: style.semiBold),
            TextSpan(text: reason),
          ],
        ),
        style: style,
      ),
    );
  }
}

class _LocationCard extends StatelessWidget {
  const _LocationCard({required this.detail, required this.onOpenMap});

  final EntryDetail detail;
  final VoidCallback onOpenMap;

  @override
  Widget build(BuildContext context) {
    final tones = context.tones;
    final entry = detail.entry;
    final hasLocation = entry.latitude != null && entry.longitude != null;
    final accuracy = detail.accuracyMeters;
    return GlCard(
      color: context.colors.fill,
      borderRadius: AppDimens.radiusList,
      shadow: const [],
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: AppDimens.space2,
        children: [
          Text('Lokasi pencatatan', style: context.textStyles.sectionTitle),
          if (!hasLocation)
            Text('Dicatat tanpa lokasi.', style: context.textStyles.body.sized(13))
          else ...[
            Wrap(
              spacing: AppDimens.space2,
              runSpacing: AppDimens.space2,
              children: [
                LocationTag(latitude: entry.latitude, longitude: entry.longitude, isChip: true),
                if (accuracy != null) TextChip('±${accuracy.round()} m', tones.neutral),
                if (detail.isInArea case final isInArea?)
                  StatusPill(
                    label: isInArea ? 'Di area pasar' : 'Di luar area',
                    tone: isInArea ? tones.success : tones.danger,
                    height: 30,
                  ),
                if (detail.locationSource == LocationSource.simulated) TextChip('Simulasi', tones.info),
              ],
            ),
            Align(
              alignment: Alignment.centerLeft,
              child: TextLink(label: 'Buka di peta ↗', onPressed: onOpenMap),
            ),
          ],
        ],
      ),
    );
  }
}

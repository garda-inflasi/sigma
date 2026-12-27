import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../../../domain/models/location.dart';
import '../../../domain/models/price_entry.dart';
import '../../../domain/models/reference_data.dart';
import '../../../domain/models/sync_overview.dart';
import '../../../domain/models/task.dart';
import '../../../routing/routes.dart';
import '../../core/formatters.dart';
import '../../core/themes/app_colors.dart';
import '../../core/themes/app_dimens.dart';
import '../../core/themes/app_motion.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/themes/app_tones.dart';
import '../../core/ui/gl_toast.dart';
import '../../core/ui/layout.dart';
import '../../core/ui/motion.dart';
import '../../core/ui/photo_tile.dart';
import '../../core/ui/pills.dart';
import '../../core/ui/pressable.dart';
import '../../core/ui/price_card.dart';
import '../../core/ui/price_keypad.dart';
import '../../core/ui/states.dart';
import '../../core/view_models/sync_status_viewmodel.dart';
import '../view_models/price_entry_viewmodel.dart';
import 'commodity_sheet.dart';
import 'location_sheet.dart';
import 'photo_sheet.dart';

/// One price in twenty seconds, without scrolling.
class PriceEntryScreen extends ConsumerStatefulWidget {
  const PriceEntryScreen({super.key, this.request, required this.askForAcceptance});

  /// Opens a commodity. Handled once per object.
  final PriceEntryRequest? request;

  /// Shows the code of conduct; true when the officer agreed.
  final Future<bool> Function(BuildContext context) askForAcceptance;

  @override
  ConsumerState<PriceEntryScreen> createState() => _PriceEntryScreenState();
}

class _PriceEntryScreenState extends ConsumerState<PriceEntryScreen> {
  final _content = GlobalKey();
  bool _isKeypadOpen = true;
  bool _isVisible = false;
  (Size, TextScaler)? _fitted;
  Timer? _announcement;

  PriceEntryViewModel get _viewModel => ref.read(priceEntryViewModelProvider.notifier);

  @override
  void initState() {
    super.initState();
    _openRequest();
  }

  @override
  void didUpdateWidget(PriceEntryScreen oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(widget.request, oldWidget.request)) _openRequest();
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    // Tabs that are not shown have their tickers off.
    final isVisible = TickerMode.valuesOf(context).enabled;
    if (isVisible && !_isVisible) Future.microtask(() => mounted ? _viewModel.refresh() : null);
    _isVisible = isVisible;
  }

  @override
  void dispose() {
    _announcement?.cancel();
    super.dispose();
  }

  void _openRequest() {
    final request = widget.request;
    if (request == null) return;
    Future.microtask(() {
      if (!mounted) return;
      setState(() => _isKeypadOpen = true);
      _fitted = null;
      _viewModel.open(request);
    });
  }

  /// With large text the keypad would cover Lokasi and Foto, so it starts collapsed.
  void _fitKeypad(double keypadTop) {
    final media = MediaQuery.of(context);
    final layout = (media.size, media.textScaler);
    if (_fitted == layout) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final box = _content.currentContext?.findRenderObject() as RenderBox?;
      if (!mounted || box == null || !box.hasSize) return;
      _fitted = layout;
      final bottom = box.localToGlobal(Offset(0, box.size.height)).dy;
      if (bottom > keypadTop && _isKeypadOpen) setState(() => _isKeypadOpen = false);
    });
  }

  Future<void> _save() async {
    final toasts = ToastHost.of(context);
    final router = GoRouter.of(context);
    final sendsOnItsOwn = ref.read(syncStatusProvider).sendsOnItsOwn;
    final isAutomatic = ref.read(syncStatusProvider).queue.isAutomatic;
    final viewModel = _viewModel;
    final outcome = await viewModel.save();
    switch (outcome) {
      case null:
        return;
      case SaveRefused(:final message):
        toasts.show(message, kind: ToastKind.error);
      case SaveNeedsAcceptance():
        // After agreeing, saving goes on without typing again.
        if (mounted && await widget.askForAcceptance(context) && mounted) await _save();
      case SaveDone():
        if (outcome.taskId case final taskId?) {
          router.go(Routes.tasks, extra: OpenTaskRequest(taskId));
        } else if (outcome.isChange) {
          router.go(Routes.tasks);
        }
        final delivery = viewModel.deliver(outcome.localId);
        if (outcome.isClockAhead) {
          toasts.show('Jam HP lebih cepat dari waktu sebenarnya. Perbaiki jam HP.', kind: ToastKind.error);
          return;
        }
        final state = sendsOnItsOwn ? await delivery : DeliveryState.waiting;
        final (message, kind) = switch (state) {
          DeliveryState.accepted => ('Harga terkirim · menunggu validasi', ToastKind.success),
          DeliveryState.conflict => ('Petugas lain mencatat harga berbeda · perlu dicek', ToastKind.error),
          DeliveryState.rejected => ('Harga ditolak server · lihat Sinkronisasi', ToastKind.error),
          DeliveryState.waiting when isAutomatic => (
            'Tersimpan di HP · dikirim otomatis saat online',
            ToastKind.dark,
          ),
          DeliveryState.waiting => ('Tersimpan di HP · kirim lewat Sinkronisasi', ToastKind.dark),
        };
        toasts.show(message, kind: kind);
    }
  }

  /// Read out once the officer stops typing, not on every key.
  void _announcePrice() {
    _announcement?.cancel();
    _announcement = Timer(AppMotion.announcePriceDelay, () {
      if (!mounted) return;
      final price = ref.read(priceEntryViewModelProvider).price;
      SemanticsService.sendAnnouncement(
        View.of(context),
        price == 0 ? 'Harga kosong' : formatRupiah(price),
        Directionality.of(context),
      );
    });
  }

  @override
  Widget build(BuildContext context) {
    final state = ref.watch(priceEntryViewModelProvider);
    final status = ref.watch(syncStatusProvider);
    ref.listen(priceEntryViewModelProvider.select((state) => state.digits), (_, _) => _announcePrice());
    final media = MediaQuery.of(context);
    final isCompact = isCompactHeight(context);
    final navTop = navBottomOffset(context) + AppDimens.navHeight;
    final keypadBottom = navTop + AppDimens.space2;
    final hasPrice = state.choice != null;
    if (hasPrice) {
      _fitKeypad(media.size.height - keypadBottom - PriceKeypad.panelHeight(isCompact: isCompact));
    }
    final gap = SizedBox(height: isCompact ? 6 : 10);
    final sendsOnItsOwn = status.sendsOnItsOwn;
    return Stack(
      children: [
        SafeArea(
          bottom: false,
          child: ContentWidth(
            child: Padding(
              padding: EdgeInsets.fromLTRB(
                AppDimens.screenPadding,
                isCompact ? 2 : AppDimens.space2,
                AppDimens.screenPadding,
                0,
              ),
              child: SingleChildScrollView(
                physics: const NeverScrollableScrollPhysics(),
                child: Column(
                  key: _content,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    _Header(state: state, status: status),
                    gap,
                    if (!hasPrice)
                      state.isLoading
                          ? const LoadingCards(count: 1, height: 180)
                          : const EmptyState(
                              icon: LucideIcons.cloudOff,
                              title: 'Data pasar belum diunduh. Sambungkan ke internet sekali.',
                            )
                    else ...[
                      _priceCard(state, isCompact: isCompact),
                      gap,
                      Row(
                        spacing: 10,
                        children: [
                          Expanded(
                            child: _LocationButton(state: state, viewModel: _viewModel),
                          ),
                          Expanded(child: _PhotoButton(state: state)),
                        ],
                      ),
                      if (!isCompact) ...[
                        const SizedBox(height: 10),
                        Text(
                          sendsOnItsOwn
                              ? 'Harga dikirim dulu, foto menyusul di latar belakang'
                              : status.queue.isAutomatic
                              ? 'Terkirim otomatis begitu ada sinyal'
                              : 'Sinkron otomatis mati · kirim lewat Sinkronisasi',
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          textAlign: TextAlign.center,
                          style: context.textStyles.caption,
                        ),
                      ],
                    ],
                  ],
                ),
              ),
            ),
          ),
        ),
        if (hasPrice)
          Positioned(
            left: AppDimens.screenPadding - 4,
            right: AppDimens.screenPadding - 4,
            bottom: keypadBottom,
            child: AnimatedSwitcher(
              duration: AppMotion.of(context).sheetEnter,
              reverseDuration: AppMotion.of(context).sheetExit,
              switchInCurve: AppMotion.standard,
              switchOutCurve: AppMotion.exit,
              layoutBuilder: (current, previous) =>
                  Stack(alignment: Alignment.bottomRight, children: [...previous, ?current]),
              transitionBuilder: (child, animation) => SlideTransition(
                position: Tween(begin: const Offset(0, 1.2), end: Offset.zero).animate(animation),
                child: child,
              ),
              child: _isKeypadOpen
                  ? PriceKeypad(
                      key: const ValueKey('keypad'),
                      onKey: _viewModel.typeKey,
                      onDelete: _viewModel.deleteDigit,
                      onClear: _viewModel.clearDigits,
                      onCollapse: () => setState(() => _isKeypadOpen = false),
                      saveLabel: sendsOnItsOwn ? 'Kirim harga' : 'Simpan ke perangkat',
                      saveIcon: sendsOnItsOwn ? LucideIcons.send : LucideIcons.save,
                      onSave: _save,
                      isSaving: state.isSaving,
                      isCompact: isCompact,
                    )
                  : Padding(
                      key: const ValueKey('pill'),
                      padding: const EdgeInsets.only(right: 4, bottom: 6),
                      child: KeypadPill(onPressed: () => setState(() => _isKeypadOpen = true)),
                    ),
            ),
          ),
      ],
    );
  }

  Widget _priceCard(PriceEntryState state, {required bool isCompact}) {
    final choice = state.choice!;
    final median = _viewModel.median;
    final deviation = median == null ? null : _viewModel.deviationFrom(median);
    final recordedPrice = choice.isRecorded ? choice.price : null;
    final recordedAt = choice.recordedAt;
    return PriceCard(
      commodityName: choice.commodity.name,
      commodityDetail: '${choice.commodity.id} · per ${choice.commodity.unit}',
      price: state.digits.isEmpty ? '' : formatNumber(state.price),
      median: median == null
          ? const MedianLine(label: 'Belum ada pembanding')
          : MedianLine(
              label: median.isRegency ? 'Median 7 hari kabupaten' : 'Median 7 hari',
              value: formatRupiah(median.median),
              verdict: deviation == null
                  ? 'Ketik harga'
                  : '${formatPercent(deviation.percent)} · ${_verdict(deviation.level)}',
              tone: deviation == null ? null : _tone(deviation.level),
            ),
      note: deviation != null && deviation.isFar
          ? const PriceNote('Jauh dari median, periksa lagi sebelum kirim.', isWarning: true)
          : recordedPrice != null
          ? PriceNote(
              'Sudah tercatat ${formatRupiah(recordedPrice)}'
              '${recordedAt == null ? '' : ' pukul ${formatTime(recordedAt)}'} · simpan untuk mengganti',
            )
          : null,
      onChangeCommodity: () => showCommoditySheet(context),
      shakeCount: state.shakeCount,
      isCompact: isCompact,
    );
  }

  String _verdict(DeviationLevel level) => switch (level) {
    DeviationLevel.sharpDrop => 'Turun tajam',
    DeviationLevel.drop => 'Turun',
    DeviationLevel.stable => 'Stabil',
    DeviationLevel.rise => 'Naik',
    DeviationLevel.sharpRise => 'Naik tajam',
    DeviationLevel.extremeRise => 'Lonjakan',
  };

  Tone _tone(DeviationLevel level) {
    final tones = context.tones;
    return switch (level) {
      DeviationLevel.sharpDrop => tones.sharpDrop,
      DeviationLevel.drop => tones.drop,
      DeviationLevel.stable => tones.success,
      DeviationLevel.rise => tones.warning,
      DeviationLevel.sharpRise => tones.sharpRise,
      DeviationLevel.extremeRise => tones.danger,
    };
  }
}

class _Header extends StatelessWidget {
  const _Header({required this.state, required this.status});

  final PriceEntryState state;
  final SyncStatus status;

  @override
  Widget build(BuildContext context) {
    final market = state.market;
    final position = state.task == null || state.position == 0
        ? ''
        : ' · komoditas ${state.position} dari ${state.commodities.length}';
    return Row(
      children: [
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Semantics(
                header: true,
                child: Text('Input harga', style: context.textStyles.screenTitle.sized(22)),
              ),
              if (market != null)
                Text(
                  '${market.name}$position',
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: context.textStyles.caption,
                ),
            ],
          ),
        ),
        const SizedBox(width: AppDimens.space2),
        NetworkPill(state: status.network, onPressed: () => context.push(Routes.sync)),
      ],
    );
  }
}

/// White button with an icon tile, a title and its state; the border says at a glance whether it is done.
class _ProofButton extends StatelessWidget {
  const _ProofButton({
    required this.title,
    required this.detail,
    required this.tone,
    required this.leading,
    required this.onPressed,
  });

  final String title;
  final String detail;
  final Tone tone;
  final Widget leading;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) => Pressable(
    onPressed: onPressed,
    semanticLabel: '$title: $detail',
    child: AnimatedContainer(
      duration: AppMotion.of(context).colorChange,
      constraints: const BoxConstraints(minHeight: 64),
      padding: const EdgeInsets.symmetric(horizontal: 11, vertical: AppDimens.space2),
      decoration: BoxDecoration(
        color: context.colors.surface,
        borderRadius: AppDimens.radiusList,
        border: Border.all(color: tone.border),
        boxShadow: AppDimens.cardShadow,
      ),
      child: Row(
        children: [
          leading,
          const SizedBox(width: 10),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(title, maxLines: 1, style: context.textStyles.body.semiBold.sized(13)),
                FittedBox(
                  fit: BoxFit.scaleDown,
                  child: Text(detail, maxLines: 1, style: context.textStyles.caption.colored(tone.ink)),
                ),
              ],
            ),
          ),
        ],
      ),
    ),
  );
}

class _IconTile extends StatelessWidget {
  const _IconTile({required this.icon, required this.tone, this.isSpinning = false});

  final IconData icon;
  final Tone tone;
  final bool isSpinning;

  @override
  Widget build(BuildContext context) => Container(
    width: 40,
    height: 40,
    decoration: BoxDecoration(color: tone.soft, borderRadius: AppDimens.radiusThumbnail),
    child: Spin(
      isActive: isSpinning,
      child: Icon(icon, size: 20, color: tone.ink),
    ),
  );
}

class _LocationButton extends StatelessWidget {
  const _LocationButton({required this.state, required this.viewModel});

  final PriceEntryState state;
  final PriceEntryViewModel viewModel;

  @override
  Widget build(BuildContext context) {
    final tones = context.tones;
    final distance = viewModel.distance;
    final (detail, tone) = state.isLocating
        ? ('Mencari GPS…', tones.neutral)
        : distance != null
        ? distance.isWithinRadius
              ? ('Di area · ±${state.location!.accuracyMeters.round()} m', tones.success)
              : ('Di luar · ${formatDistance(distance.meters)}', tones.danger)
        : switch (state.locationProblem) {
            LocationProblem.denied ||
            LocationProblem.deniedForever => ('Izin belum diberikan', tones.warning),
            LocationProblem.unavailable => ('GPS belum dapat titik', tones.warning),
            LocationProblem.notAsked || null => ('Ketuk untuk ambil', tones.warning),
          };
    return _ProofButton(
      title: 'Lokasi',
      detail: detail,
      tone: tone,
      leading: _IconTile(
        icon: state.isLocating ? LucideIcons.refreshCw : LucideIcons.mapPin,
        tone: tone,
        isSpinning: state.isLocating,
      ),
      onPressed: () => showLocationSheet(context),
    );
  }
}

class _PhotoButton extends StatelessWidget {
  const _PhotoButton({required this.state});

  final PriceEntryState state;

  @override
  Widget build(BuildContext context) {
    final tones = context.tones;
    final photo = state.photo;
    final (detail, tone) = state.isCompressing
        ? ('Mengompres…', tones.neutral)
        : photo == null
        ? ('Belum ada · ketuk', tones.warning)
        : ('JPEG · ${formatMegabytes(photo.sizeBytes)}', tones.success);
    return _ProofButton(
      title: 'Foto bukti',
      detail: detail,
      tone: tone,
      leading: photo != null && !state.isCompressing
          ? PhotoTile(state: PhotoTileState.ready, image: FileImage(File(photo.path)), size: 40)
          : _IconTile(
              icon: state.isCompressing ? LucideIcons.refreshCw : LucideIcons.camera,
              tone: tones.neutral,
              isSpinning: state.isCompressing,
            ),
      onPressed: () => showPhotoSheet(context),
    );
  }
}

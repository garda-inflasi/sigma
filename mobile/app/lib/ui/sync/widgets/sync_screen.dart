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
import '../../core/ui/choices.dart';
import '../../core/ui/gl_button.dart';
import '../../core/ui/gl_toast.dart';
import '../../core/ui/layout.dart';
import '../../core/ui/motion.dart';
import '../../core/ui/page_header.dart';
import '../../core/ui/pills.dart';
import '../../core/ui/pressable.dart';
import '../../core/ui/progress.dart';
import '../../core/ui/states.dart';
import '../../core/view_models/sync_status_viewmodel.dart';
import '../view_models/sync_viewmodel.dart';

class SyncScreen extends ConsumerStatefulWidget {
  const SyncScreen({super.key});

  @override
  ConsumerState<SyncScreen> createState() => _SyncScreenState();
}

class _SyncScreenState extends ConsumerState<SyncScreen> {
  SyncViewModel get _viewModel => ref.read(syncViewModelProvider.notifier);

  @override
  void initState() {
    super.initState();
    // Whoever looks at a waiting queue understands what the reminder is for.
    if (ref.read(syncStatusProvider).queue.unsentCount > 0) {
      Future.microtask(() => mounted ? _viewModel.requestReminderPermission() : null);
    }
  }

  Future<void> _syncNow() async {
    final toasts = ToastHost.of(context);
    final message = await _viewModel.syncNow();
    if (message == null) return;
    toasts.show(message.text, kind: message.isSuccess ? ToastKind.success : ToastKind.dark);
  }

  void _openEntry(PriceEntry entry, SyncStatus status) {
    if (entry.state == EntryState.conflict) {
      context.push(Routes.conflict(entry.localId));
    } else if (entry.state == EntryState.rejected) {
      context.go(
        Routes.priceEntry,
        extra: PriceEntryRequest(
          taskId: entry.taskId,
          marketId: entry.marketId,
          commodityId: entry.commodityId,
          priceType: entry.priceType,
        ),
      );
    } else if (entry.photoState == PhotoState.failed && !status.isOnline) {
      ToastHost.of(context).show('Butuh sinyal untuk mengunggah foto');
    } else {
      _syncNow();
    }
  }

  @override
  Widget build(BuildContext context) {
    final status = ref.watch(syncStatusProvider);
    final isBusy = ref.watch(syncViewModelProvider);
    final queue = status.queue;
    // The newest first: that is the one the officer looks for.
    final waiting = [
      for (final entry in queue.entries.reversed)
        if (entry.isInQueue || entry.state == EntryState.conflict) entry,
    ];
    return PushedPage(
      title: 'Sinkronisasi',
      trailing: NetworkPill(state: status.network),
      children: [
        _Hero(
          status: status,
          isBusy: isBusy,
          onSync: _syncNow,
          onReadCode: () => context.push(Routes.codeOfConduct),
        ),
        GlListCard(
          borderRadius: AppDimens.radiusCard,
          children: [
            GlSwitchRow(
              title: 'Sinkron otomatis di latar belakang',
              description: 'Kirim antrean saat sinyal kembali, walau aplikasi ditutup',
              isOn: queue.isAutomatic,
              onChanged: (isOn) async {
                final toasts = ToastHost.of(context);
                toasts.show(await _viewModel.setAutomatic(isAutomatic: isOn));
              },
            ),
            GlSwitchRow(
              title: 'Foto hanya lewat Wi-Fi',
              description: 'Harga tetap dikirim lewat data seluler',
              isOn: queue.doPhotosNeedWifi,
              onChanged: (isOn) async {
                final toasts = ToastHost.of(context);
                final problem = await _viewModel.setPhotosNeedWifi(isNeeded: isOn);
                if (problem != null) toasts.show(problem, kind: ToastKind.error);
              },
            ),
          ],
        ),
        Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: AppDimens.space2,
          children: [
            Row(
              children: [
                Expanded(
                  child: Semantics(
                    header: true,
                    child: Text('Antrean di perangkat', style: context.textStyles.sectionTitle),
                  ),
                ),
                Text('ID lokal unik, anti-duplikat', style: context.textStyles.caption),
              ],
            ),
            if (waiting.isEmpty)
              const GlCard(
                padding: EdgeInsets.zero,
                child: EmptyState(
                  icon: LucideIcons.check,
                  isDone: true,
                  title: 'Antrean kosong',
                  description: 'Semua harga dan foto sudah di server.',
                ),
              )
            else
              GlListCard(
                children: [
                  for (final entry in waiting)
                    _QueueRow(entry: entry, onPressed: () => _openEntry(entry, status)),
                ],
              ),
          ],
        ),
      ],
    );
  }
}

class _Hero extends StatelessWidget {
  const _Hero({required this.status, required this.isBusy, required this.onSync, required this.onReadCode});

  final SyncStatus status;
  final bool isBusy;
  final VoidCallback onSync;
  final VoidCallback onReadCode;

  @override
  Widget build(BuildContext context) {
    final tones = context.tones;
    final queue = status.queue;
    final count = queue.unsentCount;
    final last = queue.lastSyncedAt;
    final lastTime = last == null ? null : formatMoment(last, clock.now());
    final isDone = !queue.hasWork || queue.isWaitingForWifi;
    final needsAcceptance = queue.isAcceptanceRequired && count > 0;
    final (IconData icon, Tone tone, String title, String detail, double progress) = queue.isRunning
        ? (
            LucideIcons.refreshCw,
            tones.accent,
            'Mengirim ${(queue.sent + 1).clamp(1, queue.total == 0 ? 1 : queue.total)} '
                'dari ${queue.total == 0 ? 1 : queue.total}',
            'Aman bila sinyal putus lagi',
            queue.total == 0 ? 0 : queue.sent / queue.total,
          )
        : needsAcceptance
        ? (
            LucideIcons.fileText,
            tones.warning,
            '$count entri menunggu',
            'Ada kode etik baru yang perlu disetujui dulu',
            0.06,
          )
        : !status.isOnline
        ? (
            LucideIcons.cloudOff,
            tones.neutral,
            count == 0 ? 'Tidak ada antrean' : '$count entri tersimpan di HP',
            'Menunggu sinyal untuk dikirim',
            0.06,
          )
        : !isDone
        ? (
            LucideIcons.cloudUpload,
            tones.warning,
            count == 0 ? 'Tugas selesai belum terkirim' : '$count entri belum terkirim',
            lastTime == null ? 'Belum pernah sinkron' : 'Terakhir sinkron $lastTime',
            0.06,
          )
        : (
            LucideIcons.check,
            tones.success,
            'Semua data terkirim',
            queue.isWaitingForWifi
                ? 'Foto menunggu Wi-Fi${lastTime == null ? '' : ' · terakhir $lastTime'}'
                : lastTime == null
                ? 'Belum ada yang perlu dikirim'
                : 'Terakhir sinkron $lastTime',
            1,
          );
    final isSending = queue.isRunning || isBusy;
    return GlCard(
      borderRadius: AppDimens.radiusKeypad,
      shadow: AppDimens.heroShadow,
      padding: const EdgeInsets.all(AppDimens.space5 - 1),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: AppDimens.space4,
        children: [
          Row(
            spacing: AppDimens.cardGap,
            children: [
              Container(
                width: 52,
                height: 52,
                decoration: BoxDecoration(color: tone.soft, borderRadius: AppDimens.radiusMedium),
                child: Spin(
                  isActive: queue.isRunning,
                  child: Icon(icon, size: 26, color: tone.ink),
                ),
              ),
              Expanded(
                child: Semantics(
                  liveRegion: true,
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(title, style: context.textStyles.sheetTitle),
                      Text(
                        detail,
                        style: context.textStyles.body.sized(13).colored(context.colors.textMuted),
                      ),
                    ],
                  ),
                ),
              ),
            ],
          ),
          ProgressBar(value: progress, color: tone.dot),
          if (needsAcceptance && !isSending)
            GlButton(label: 'Baca dan setujui', onPressed: onReadCode)
          else
            GlButton(
              label: isSending ? 'Sedang menyinkronkan…' : 'Sinkron sekarang',
              variant: isSending
                  ? GlButtonVariant.soft
                  : isDone && status.isOnline
                  ? GlButtonVariant.secondary
                  : GlButtonVariant.primary,
              onPressed: isSending ? null : onSync,
            ),
        ],
      ),
    );
  }
}

class _QueueRow extends StatelessWidget {
  const _QueueRow({required this.entry, required this.onPressed});

  final PriceEntry entry;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final tones = context.tones;
    final (label, tone) = switch (entry.state) {
      EntryState.pending => ('Menunggu', tones.warning),
      EntryState.sending => ('Mengirim', tones.accent),
      EntryState.photoPending => switch (entry.photoState) {
        PhotoState.waitingForWifi => ('Tunggu Wi-Fi', tones.info),
        PhotoState.failed => ('Foto gagal', tones.danger),
        _ => ('Foto menunggu', tones.warning),
      },
      EntryState.rejected => ('Ditolak', tones.danger),
      EntryState.conflict || EntryState.done => ('Perlu dicek', tones.danger),
    };
    final id = entry.localId;
    final shortId = id.length > 6 ? '${id.substring(0, 4)}…${id.substring(id.length - 2)}' : id;
    final hasPhoto = entry.photoState != PhotoState.none;
    final time = formatMoment(entry.recordedAt, clock.now());
    final problem = entry.state == EntryState.rejected || entry.photoState == PhotoState.failed
        ? entry.problem
        : null;
    return Pressable(
      onPressed: onPressed,
      semanticLabel:
          '${entry.commodityName}, ${formatRupiah(entry.price)}, dicatat $time, $label'
          '${problem == null ? '' : ', $problem'}',
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: AppDimens.space4, vertical: 10),
        child: Row(
          children: [
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(entry.commodityName, style: context.textStyles.body.medium),
                  Text(
                    '${formatRupiah(entry.price)} · $shortId · $time${hasPhoto ? ' · foto' : ''}',
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: context.textStyles.code.sized(11),
                  ),
                  if (problem != null)
                    Text(problem, style: context.textStyles.caption.colored(context.colors.dangerInk)),
                ],
              ),
            ),
            const SizedBox(width: AppDimens.space2),
            StatusPill(label: label, tone: tone, height: 24, isLive: entry.state == EntryState.sending),
          ],
        ),
      ),
    );
  }
}

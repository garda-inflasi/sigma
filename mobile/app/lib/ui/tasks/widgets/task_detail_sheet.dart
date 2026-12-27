import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../../../domain/models/app_failure.dart';
import '../../../domain/models/price_entry.dart';
import '../../../domain/models/reference_data.dart';
import '../../../domain/models/task.dart';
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
import '../../core/ui/pills.dart';
import '../../core/ui/pressable.dart';
import '../../core/ui/progress.dart';
import '../../core/ui/states.dart';
import '../view_models/task_detail_viewmodel.dart';
import 'task_labels.dart';

/// [context] must stay after the sheet is closed: it is used to go on to Input.
Future<void> showTaskDetailSheet(BuildContext context, String taskId) {
  final router = GoRouter.of(context);
  return showGlBottomSheet(
    context,
    label: 'Detail tugas',
    builder: (_) => TaskDetailSheet(taskId: taskId, router: router),
  );
}

class TaskDetailSheet extends ConsumerStatefulWidget {
  const TaskDetailSheet({super.key, required this.taskId, required this.router});

  final String taskId;
  final GoRouter router;

  @override
  ConsumerState<TaskDetailSheet> createState() => _TaskDetailSheetState();
}

class _TaskDetailSheetState extends ConsumerState<TaskDetailSheet> {
  bool _isCompleting = false;

  void _record(FieldTask task, TaskItem item) {
    Navigator.pop(context);
    widget.router.go(
      Routes.priceEntry,
      extra: PriceEntryRequest(
        taskId: task.id,
        marketId: task.marketId,
        commodityId: item.commodityId,
        priceType: task.priceType,
      ),
    );
  }

  void _openConflict(String localId) {
    Navigator.pop(context);
    widget.router.push(Routes.conflict(localId));
  }

  Future<void> _complete(FieldTask task) async {
    final toasts = ToastHost.of(context);
    setState(() => _isCompleting = true);
    final problem = await ref.read(taskDetailViewModelProvider(widget.taskId).notifier).complete();
    if (mounted) {
      setState(() => _isCompleting = false);
      if (problem == null) Navigator.pop(context);
    }
    toasts.show(
      problem ?? '${task.marketName} ditandai selesai',
      kind: problem == null ? ToastKind.success : ToastKind.error,
    );
  }

  @override
  Widget build(BuildContext context) {
    final detail = ref.watch(taskDetailViewModelProvider(widget.taskId));
    final state = detail.value;
    if (state == null) {
      final error = detail.isLoading ? null : detail.error;
      return GlBottomSheet(
        children: [
          if (error == null)
            const LoadingCards(count: 2)
          else
            ErrorCard(
              message: error is AppFailure ? error.message : 'Tugas tidak bisa dibuka.',
              requestId: error is AppFailure ? error.requestId : null,
              onRetry: ref.read(taskDetailViewModelProvider(widget.taskId).notifier).retry,
            ),
        ],
      );
    }
    final task = state.detail.task;
    final next = state.next;
    return GlBottomSheet(
      pinned: [
        _Header(task),
        _Facts(task: task, market: state.market),
        Row(
          children: [
            Expanded(
              child: Semantics(
                header: true,
                child: Text('Checklist komoditas', style: context.textStyles.sectionTitle),
              ),
            ),
            Text(
              state.missingCount == 0 ? 'Semua terisi' : '${state.missingCount} belum diisi',
              style: context.textStyles.caption,
            ),
          ],
        ),
      ],
      footer: [
        if (next != null)
          GlButton(label: 'Isi berikutnya: ${next.name}', onPressed: () => _record(task, next))
        else if (task.status == TaskStatus.completed || task.isCompletionQueued)
          GlButton(
            label: task.isCompletionQueued ? 'Selesai · menunggu terkirim' : 'Tugas selesai',
            isEnabled: false,
            onPressed: null,
          )
        else
          GlButton(label: 'Tandai tugas selesai', isBusy: _isCompleting, onPressed: () => _complete(task)),
      ],
      children: [
        GlListCard(
          children: [
            for (final item in state.items)
              _ItemRow(
                key: ValueKey(item.commodityId),
                item: item,
                onRecord: () => _record(task, item),
                onOpenConflict: _openConflict,
              ),
          ],
        ),
      ],
    );
  }
}

class _Header extends StatelessWidget {
  const _Header(this.task);

  final FieldTask task;

  @override
  Widget build(BuildContext context) {
    final type = task.priceTypeLabel;
    return Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Semantics(
                header: true,
                child: Text(task.marketName, style: context.textStyles.screenTitle.sized(22)),
              ),
              Text(
                '${task.marketId} · ${type[0].toUpperCase()}${type.substring(1)} · s.d. ${task.dueTime}',
                style: context.textStyles.code,
              ),
            ],
          ),
        ),
        const SizedBox(width: AppDimens.space2),
        StatusPill(label: task.statusLabel, tone: task.tone(context)),
      ],
    );
  }
}

class _Facts extends StatelessWidget {
  const _Facts({required this.task, required this.market});

  final FieldTask task;
  final Market? market;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final styles = context.textStyles;
    final accent = context.tones.accent;
    final market = this.market;
    Widget box({required Color color, required Color border, required List<Widget> children}) => Expanded(
      child: Container(
        padding: const EdgeInsets.all(AppDimens.space3),
        decoration: BoxDecoration(
          color: color,
          borderRadius: AppDimens.radiusMedium,
          border: Border.all(color: border),
        ),
        child: Column(crossAxisAlignment: CrossAxisAlignment.start, spacing: 3, children: children),
      ),
    );
    return IntrinsicHeight(
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: 10,
        children: [
          box(
            color: colors.fill,
            border: colors.border,
            children: [
              Text('Progres', style: styles.caption),
              Text.rich(
                TextSpan(
                  children: [
                    TextSpan(text: '${task.completedCount}', style: styles.sheetTitle),
                    TextSpan(
                      text: ' / ${task.target}',
                      style: styles.cardTitle.sized(14).colored(colors.textMuted),
                    ),
                  ],
                ),
              ),
              ProgressBar(value: task.target == 0 ? 0 : task.completedCount / task.target, height: 6),
            ],
          ),
          box(
            color: accent.soft,
            border: accent.border,
            children: [
              Row(
                spacing: 6,
                children: [
                  Icon(LucideIcons.mapPin, size: 14, color: accent.ink),
                  Expanded(
                    child: Text(
                      'Geofence pasar',
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: styles.caption.semiBold.colored(accent.ink),
                    ),
                  ),
                ],
              ),
              if (market == null)
                Text('Belum diunduh', style: styles.caption.colored(accent.ink))
              else ...[
                Text(
                  '${market.latitude.toStringAsFixed(4)}, ${market.longitude.toStringAsFixed(4)}',
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: styles.code.colored(accent.ink),
                ),
                Text('Radius ${market.radiusMeters} m', style: styles.caption.colored(accent.ink)),
              ],
            ],
          ),
        ],
      ),
    );
  }
}

class _ItemRow extends StatelessWidget {
  const _ItemRow({super.key, required this.item, required this.onRecord, required this.onOpenConflict});

  final TaskItem item;
  final VoidCallback onRecord;
  final ValueChanged<String> onOpenConflict;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final tones = context.tones;
    final isRejected = item.state == TaskItemState.rejected;
    final (detail, ink) = switch (item.state) {
      TaskItemState.notFilled => ('Belum diisi · per ${item.unit}', colors.textMuted),
      TaskItemState.rejected => ('Ditolak · catat ulang', colors.dangerInk),
      TaskItemState.onPhone => ('Tersimpan di HP · belum terkirim', colors.textMuted),
      TaskItemState.photoPending => ('Terkirim · foto belum terunggah', tones.warning.ink),
      TaskItemState.onServer => switch (item.serverStatus) {
        ServerStatus.submitted => ('Menunggu validasi', tones.warning.ink),
        ServerStatus.validated => ('Divalidasi', tones.accent.ink),
        ServerStatus.published => ('Dipublikasi', tones.success.ink),
        ServerStatus.rejected => ('Ditolak', colors.dangerInk),
        ServerStatus.conflict || ServerStatus.draft || null => ('Perlu dicek', colors.dangerInk),
      },
    };
    final price = item.price;
    final localId = item.localId;
    final isConflict = item.serverStatus == ServerStatus.conflict && localId != null;
    return Padding(
      padding: const EdgeInsets.fromLTRB(AppDimens.space3, 4, AppDimens.space3, 4),
      child: Row(
        children: [
          ExcludeSemantics(child: _Mark(item: item)),
          const SizedBox(width: AppDimens.space3),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(item.name, style: context.textStyles.body.medium),
                Text(detail, style: context.textStyles.caption.colored(ink)),
              ],
            ),
          ),
          const SizedBox(width: AppDimens.space2),
          if (item.needsPrice)
            GlButton(
              label: isRejected ? 'Catat ulang' : 'Mulai isi',
              semanticLabel: '${isRejected ? 'Catat ulang' : 'Mulai isi'} ${item.name}',
              variant: isRejected ? GlButtonVariant.danger : GlButtonVariant.soft,
              size: GlButtonSize.compact,
              isExpanded: false,
              onPressed: onRecord,
            )
          else
            Pressable(
              onPressed: isConflict ? () => onOpenConflict(localId) : null,
              isButton: isConflict,
              child: Container(
                constraints: const BoxConstraints(minHeight: 34),
                padding: const EdgeInsets.symmetric(horizontal: 10),
                decoration: BoxDecoration(color: colors.fill, borderRadius: AppDimens.radiusSmall),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Text(
                      price == null ? 'Terisi' : formatRupiah(price),
                      style: context.textStyles.body.semiBold,
                    ),
                  ],
                ),
              ),
            ),
        ],
      ),
    );
  }
}

class _Mark extends StatelessWidget {
  const _Mark({required this.item});

  final TaskItem item;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    if (item.state == TaskItemState.notFilled) {
      return DashedBorder(
        color: colors.fieldBorder,
        borderRadius: AppDimens.radiusFull,
        child: const SizedBox.square(dimension: 26),
      );
    }
    final isRejected = item.state == TaskItemState.rejected;
    return Container(
      width: 26,
      height: 26,
      decoration: BoxDecoration(color: isRejected ? colors.danger : colors.accent, shape: BoxShape.circle),
      child: Icon(isRejected ? LucideIcons.x : LucideIcons.check, size: 15, color: colors.surface),
    );
  }
}

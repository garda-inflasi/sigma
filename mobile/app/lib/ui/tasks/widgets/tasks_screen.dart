import 'dart:async';

import 'package:clock/clock.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../../../domain/models/app_failure.dart';
import '../../../domain/models/officer_profile.dart';
import '../../../domain/models/task.dart';
import '../../../routing/routes.dart';
import '../../core/formatters.dart';
import '../../core/themes/app_colors.dart';
import '../../core/themes/app_dimens.dart';
import '../../core/themes/app_motion.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/ui/brand.dart';
import '../../core/ui/gl_button.dart';
import '../../core/ui/gl_toast.dart';
import '../../core/ui/layout.dart';
import '../../core/ui/motion.dart';
import '../../core/ui/pills.dart';
import '../../core/ui/pressable.dart';
import '../../core/ui/progress.dart';
import '../../core/ui/states.dart';
import '../../core/ui/task_card.dart';
import '../../core/view_models/profile_viewmodel.dart';
import '../../core/view_models/sync_status_viewmodel.dart';
import '../view_models/tasks_viewmodel.dart';
import 'task_detail_sheet.dart';
import 'task_labels.dart';

class TasksScreen extends ConsumerStatefulWidget {
  const TasksScreen({super.key, this.request});

  /// Opens the sheet of a task once this tab has settled. Handled once per object.
  final OpenTaskRequest? request;

  @override
  ConsumerState<TasksScreen> createState() => _TasksScreenState();
}

class _TasksScreenState extends ConsumerState<TasksScreen> {
  Timer? _opening;

  @override
  void initState() {
    super.initState();
    _openRequest();
  }

  @override
  void didUpdateWidget(TasksScreen oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(widget.request, oldWidget.request)) _openRequest();
  }

  @override
  void dispose() {
    _opening?.cancel();
    super.dispose();
  }

  void _openRequest() {
    final request = widget.request;
    _opening?.cancel();
    if (request == null) return;
    _opening = Timer(AppMotion.reopenSheetDelay, () {
      // Whoever went on to another tab is not called back.
      if (mounted && TickerMode.valuesOf(context).enabled) showTaskDetailSheet(context, request.taskId);
    });
  }

  Future<void> _refresh() async {
    final toasts = ToastHost.of(context);
    final problem = await ref.read(tasksViewModelProvider.notifier).refresh();
    if (problem != null) toasts.show(problem);
  }

  @override
  Widget build(BuildContext context) {
    final tasks = ref.watch(tasksViewModelProvider);
    final profile = ref.watch(profileViewModelProvider).value;
    final status = ref.watch(syncStatusProvider);
    final state = tasks.value;
    final error = tasks.isLoading ? null : tasks.error;
    final sections = [
      if (!status.isOnline) _OfflineBanner(waiting: status.queue.unsentCount),
      if (state == null && error != null)
        ErrorCard(
          message: error is AppFailure ? error.message : 'Tugas tidak bisa dimuat.',
          requestId: error is AppFailure ? error.requestId : null,
          onRetry: ref.read(tasksViewModelProvider.notifier).retry,
        )
      else if (state == null)
        const LoadingCards()
      else ...[
        _DayProgress(state),
        _Filters(state: state, onSelected: ref.read(tasksViewModelProvider.notifier).select),
        _TaskList(state, mayRecord: profile?.mayRecord ?? true),
      ],
    ];
    return SafeArea(
      bottom: false,
      child: ContentWidth(
        child: Column(
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(
                AppDimens.screenPadding,
                AppDimens.space2,
                AppDimens.screenPadding,
                0,
              ),
              child: _Header(profile: profile, status: status),
            ),
            Expanded(
              child: RefreshIndicator(
                color: context.colors.accent,
                backgroundColor: context.colors.surface,
                onRefresh: _refresh,
                child: ListView(
                  physics: const AlwaysScrollableScrollPhysics(),
                  padding: const EdgeInsets.fromLTRB(
                    AppDimens.screenPadding,
                    AppDimens.cardGap,
                    AppDimens.screenPadding,
                    124,
                  ),
                  children: [
                    for (final (index, section) in sections.indexed) ...[
                      if (index > 0) const SizedBox(height: AppDimens.cardGap),
                      RiseIn(index: index, child: section),
                    ],
                  ],
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _Header extends StatelessWidget {
  const _Header({required this.profile, required this.status});

  final OfficerProfile? profile;
  final SyncStatus status;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final profile = this.profile;
    final region = profile?.regencyName;
    return GlCard(
      borderRadius: AppDimens.radiusHeader,
      padding: const EdgeInsets.fromLTRB(AppDimens.space3, 5, 5, 5),
      shadow: AppDimens.heroShadow,
      child: Row(
        children: [
          const AppLogo(),
          const SizedBox(width: 10),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Semantics(
                  header: true,
                  child: Text(
                    profile == null ? 'Halo' : 'Halo, ${profile.firstName}',
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: context.textStyles.header,
                  ),
                ),
                if (region != null)
                  Text(
                    formatRegion(region),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: context.textStyles.headerCaption,
                  ),
              ],
            ),
          ),
          const SizedBox(width: AppDimens.space2),
          SyncPill(
            state: SyncPillState.of(
              isOnline: status.isOnline,
              sending: status.sending,
              waiting: status.queue.unsentCount,
              conflicts: status.queue.conflictCount,
            ),
            onPressed: () => context.push(Routes.sync),
          ),
          const SizedBox(width: 6),
          Pressable(
            onPressed: () => context.go(Routes.profile),
            semanticLabel: 'Buka profil',
            child: Container(
              width: 40,
              height: 40,
              alignment: Alignment.center,
              decoration: BoxDecoration(color: colors.accentSoft, shape: BoxShape.circle),
              child: Text(
                profile?.initials ?? '',
                textScaler: TextScaler.noScaling,
                style: context.textStyles.header.sized(13).colored(colors.accentInk),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _OfflineBanner extends StatelessWidget {
  const _OfflineBanner({required this.waiting});

  final int waiting;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    return Container(
      padding: const EdgeInsets.all(AppDimens.space4),
      decoration: BoxDecoration(color: colors.primary, borderRadius: AppDimens.radiusList),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: AppDimens.space3,
        children: [
          Icon(LucideIcons.cloudOff, size: 20, color: colors.accentOnPrimary),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              spacing: 2,
              children: [
                Text(
                  'Anda sedang offline',
                  style: context.textStyles.body.semiBold.colored(colors.onPrimary),
                ),
                Text(
                  waiting == 0
                      ? 'Tetap isi harga seperti biasa. Semua data sebelumnya sudah terkirim.'
                      : 'Tetap isi harga seperti biasa. $waiting entri tersimpan aman di HP dan '
                            'terkirim otomatis saat sinyal kembali.',
                  style: context.textStyles.body.sized(13).colored(colors.onPrimaryMuted),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

class _DayProgress extends StatelessWidget {
  const _DayProgress(this.state);

  final TasksState state;

  @override
  Widget build(BuildContext context) {
    final styles = context.textStyles;
    final colors = context.colors;
    final active = state.active;
    final next = state.nextDue;
    return GlCard(
      shadow: AppDimens.heroShadow,
      padding: const EdgeInsets.symmetric(horizontal: AppDimens.space4 + 2, vertical: AppDimens.space4 + 2),
      child: Row(
        spacing: AppDimens.space4,
        children: [
          ProgressRing(value: state.target == 0 ? 0 : state.completedCount / state.target),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              spacing: 2,
              children: [
                Text('Target hari ini · ${formatDay(clock.now())}', style: styles.caption),
                Text.rich(
                  TextSpan(
                    children: [
                      TextSpan(text: '${state.completedCount}', style: styles.price.sized(22)),
                      TextSpan(
                        text: ' / ${state.target} komoditas',
                        style: styles.cardTitle.sized(15).colored(colors.textMuted),
                      ),
                    ],
                  ),
                ),
                Text(switch (next) {
                  _ when state.tasks.isEmpty => 'Belum ada tugas',
                  _ when active.isEmpty => 'Semua tugas selesai',
                  null => '${active.length} tugas aktif · semua lewat tenggat',
                  final next => '${active.length} tugas aktif · terdekat ${next.dueTime}',
                }, style: styles.caption.medium.colored(colors.accentInk)),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

class _Filters extends StatelessWidget {
  const _Filters({required this.state, required this.onSelected});

  static const _filters = <(TaskStatus?, String)>[
    (null, 'Semua'),
    (TaskStatus.inProgress, 'Berjalan'),
    (TaskStatus.notStarted, 'Belum'),
    (TaskStatus.overdue, 'Terlambat'),
    (TaskStatus.completed, 'Selesai'),
  ];

  final TasksState state;
  final ValueChanged<TaskStatus?> onSelected;

  @override
  Widget build(BuildContext context) => SingleChildScrollView(
    scrollDirection: Axis.horizontal,
    clipBehavior: Clip.none,
    child: Row(
      spacing: AppDimens.space2,
      children: [
        for (final (status, label) in _filters)
          GlChip(
            label: label,
            count: state.count(status),
            isSelected: state.filter == status,
            onPressed: () => onSelected(status),
          ),
      ],
    ),
  );
}

class _TaskList extends StatelessWidget {
  const _TaskList(this.state, {required this.mayRecord});

  final TasksState state;
  final bool mayRecord;

  @override
  Widget build(BuildContext context) {
    final shown = state.shown;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: AppDimens.cardGap,
      children: [
        Row(
          children: [
            Expanded(
              child: Semantics(
                header: true,
                child: Text('Tugas dari koordinator', style: context.textStyles.sectionTitle),
              ),
            ),
            if (shown.isNotEmpty) Text('Geser untuk melihat semua', style: context.textStyles.caption),
          ],
        ),
        if (shown.isEmpty)
          state.filter != null
              ? const EmptyState(title: 'Tidak ada tugas dengan status ini.')
              : EmptyState(
                  icon: LucideIcons.clipboardCheck,
                  title: 'Belum ada tugas dari koordinator.',
                  description: mayRecord
                      ? 'Harga tetap bisa dicatat tanpa tugas.'
                      : 'Akun ini tidak mencatat harga.',
                  action: !mayRecord
                      ? null
                      : GlButton(
                          label: 'Catat harga',
                          size: GlButtonSize.medium,
                          isExpanded: false,
                          onPressed: () => context.go(Routes.priceEntry),
                        ),
                ),
        for (final task in shown)
          TaskCard(
            key: ValueKey(task.id),
            marketName: task.marketName,
            detail: '${task.marketId} · Harga ${task.priceTypeLabel}',
            statusLabel: task.statusLabel,
            tone: task.tone(context),
            done: task.completedCount,
            total: task.target,
            dueLabel: task.dueLabel,
            isLate: task.status == TaskStatus.overdue,
            onPressed: () => showTaskDetailSheet(context, task.id),
          ),
      ],
    );
  }
}

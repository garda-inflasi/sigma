import 'package:clock/clock.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../../../domain/models/history.dart';
import '../../../domain/models/price_entry.dart';
import '../../../routing/routes.dart';
import '../../core/formatters.dart';
import '../../core/themes/app_colors.dart';
import '../../core/themes/app_dimens.dart';
import '../../core/themes/app_motion.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/themes/app_tones.dart';
import '../../core/ui/choices.dart';
import '../../core/ui/gl_toast.dart';
import '../../core/ui/layout.dart';
import '../../core/ui/photo_tile.dart';
import '../../core/ui/pills.dart';
import '../../core/ui/pressable.dart';
import '../../core/ui/states.dart';
import '../../core/ui/text_link.dart';
import '../../core/view_models/sync_status_viewmodel.dart';
import '../view_models/entry_detail_viewmodel.dart';
import '../view_models/history_viewmodel.dart';
import 'entry_detail_sheet.dart';
import 'history_labels.dart';

class HistoryScreen extends ConsumerStatefulWidget {
  const HistoryScreen({super.key, this.request});

  /// Shows refused prices only. Handled once per object.
  final OpenRejectedRequest? request;

  @override
  ConsumerState<HistoryScreen> createState() => _HistoryScreenState();
}

class _HistoryScreenState extends ConsumerState<HistoryScreen> {
  /// The next page is on its way before the officer reaches the end.
  static const _loadMoreBefore = 600.0;

  @override
  void initState() {
    super.initState();
    if (widget.request != null) Future.microtask(_showRejected);
  }

  @override
  void didUpdateWidget(HistoryScreen oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.request != null && !identical(widget.request, oldWidget.request)) {
      Future.microtask(_showRejected);
    }
  }

  void _showRejected() {
    if (mounted) ref.read(historyViewModelProvider.notifier).showRejected().ignore();
  }

  Future<void> _refresh() async {
    final toasts = ToastHost.of(context);
    final problem = await ref.read(historyViewModelProvider.notifier).refresh();
    if (problem != null) toasts.show(problem);
  }

  bool _onScroll(ScrollNotification notification) {
    if (notification.depth == 0 && notification.metrics.extentAfter < _loadMoreBefore) {
      ref.read(historyViewModelProvider.notifier).loadMore().ignore();
    }
    return false;
  }

  @override
  Widget build(BuildContext context) {
    final status = ref.watch(syncStatusProvider);
    final viewModel = ref.read(historyViewModelProvider.notifier);
    final loaded = ref.watch(historyViewModelProvider);
    final state = loaded.value;
    final conflicts = status.queue.conflicts;
    return SafeArea(
      bottom: false,
      child: ContentWidth(
        child: Column(
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(AppDimens.screenPadding, 10, AppDimens.screenPadding, 10),
              child: Row(
                children: [
                  Expanded(
                    child: Semantics(
                      header: true,
                      child: Text('Riwayat', style: context.textStyles.screenTitle),
                    ),
                  ),
                  SyncPill(
                    state: SyncPillState.of(
                      isOnline: status.isOnline,
                      sending: status.sending,
                      waiting: status.queue.unsentCount,
                      conflicts: status.queue.conflictCount,
                    ),
                    onPressed: () => context.push(Routes.sync),
                  ),
                ],
              ),
            ),
            Expanded(
              child: RefreshIndicator(
                color: context.colors.accent,
                backgroundColor: context.colors.surface,
                onRefresh: _refresh,
                child: NotificationListener<ScrollNotification>(
                  onNotification: _onScroll,
                  child: CustomScrollView(
                    physics: const AlwaysScrollableScrollPhysics(),
                    slivers: [
                      _box(
                        GlSegmented(
                          labels: const ['Semua', 'Di perangkat', 'Di server'],
                          counts: state == null
                              ? null
                              : [for (final tab in HistoryTab.values) state.count(tab)],
                          selectedIndex: (state?.tab ?? HistoryTab.all).index,
                          onSelected: (index) => viewModel.select(HistoryTab.values[index]),
                        ),
                        top: AppDimens.space1,
                      ),
                      if (state?.rejected != null)
                        _box(
                          Align(
                            alignment: Alignment.centerLeft,
                            child: GlChip(
                              label: 'Ditolak  ✕',
                              semanticLabel: 'Hanya yang ditolak. Ketuk untuk menampilkan semua',
                              isSelected: true,
                              height: 34,
                              onPressed: () => viewModel.select(HistoryTab.onServer),
                            ),
                          ),
                        ),
                      if (conflicts.isNotEmpty) _box(_ConflictCard(conflicts)),
                      if (!status.isOnline)
                        if (state?.history.serverTime case final serverTime?)
                          _box(
                            Text(
                              'Data server per ${formatDateTime(serverTime)}',
                              style: context.textStyles.caption,
                            ),
                          ),
                      if (state == null)
                        _box(
                          loaded.hasError && !loaded.isLoading
                              ? ErrorCard(
                                  message: 'Riwayat tidak bisa dibuka.',
                                  onRetry: () => ref.invalidate(historyViewModelProvider),
                                )
                              : const LoadingCards(),
                        )
                      else
                        ..._entries(context, state),
                      const SliverToBoxAdapter(child: SizedBox(height: 124)),
                    ],
                  ),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }

  Widget _box(Widget child, {double top = AppDimens.cardGap}) => SliverPadding(
    padding: EdgeInsets.fromLTRB(AppDimens.screenPadding, top, AppDimens.screenPadding, 0),
    sliver: SliverToBoxAdapter(child: child),
  );

  List<Widget> _entries(BuildContext context, HistoryState state) {
    final entries = state.shown;
    final failure = state.failure;
    final hasNothing = entries.isEmpty && !state.isLoadingMore;
    if (hasNothing && failure != null && !failure.isOffline) {
      return [_box(ErrorCard(message: failure.message, requestId: failure.requestId, onRetry: _refresh))];
    }
    if (hasNothing) return [_box(const EmptyState(title: 'Belum ada entri di sini.'))];
    final days = _days(entries);
    return [
      for (final (index, day) in days.indexed)
        SliverMainAxisGroup(
          slivers: [
            _box(
              DayHeading(
                '${formatDayHeading(day.first.recordedAt, clock.now())} · ${day.length}'
                // The rest of this day may be on the next page.
                '${state.hasMore && index == days.length - 1 ? '+' : ''} entri',
              ),
              top: AppDimens.space4,
            ),
            SliverPadding(
              padding: const EdgeInsets.fromLTRB(
                AppDimens.screenPadding,
                AppDimens.space2,
                AppDimens.screenPadding,
                0,
              ),
              sliver: DecoratedSliver(
                decoration: BoxDecoration(
                  color: context.colors.surface,
                  borderRadius: AppDimens.radiusCard,
                  border: Border.all(color: context.colors.border),
                  boxShadow: AppDimens.cardShadow,
                ),
                sliver: SliverList.separated(
                  itemCount: day.length,
                  separatorBuilder: (context, _) => ColoredBox(
                    color: context.colors.border,
                    child: const SizedBox(height: 1, width: double.infinity),
                  ),
                  itemBuilder: (context, row) => _EntryRow(
                    key: ValueKey(day[row].key),
                    entry: day[row],
                    onPressed: () => showEntryDetailSheet(context, day[row].key),
                  ),
                ),
              ),
            ),
          ],
        ),
      if (state.isLoadingMore)
        _box(const LoadingCards(height: 72))
      else if (failure != null && state.hasMore)
        _box(
          Center(
            child: TextLink(
              label: failure.isOffline ? 'Belum ada sinyal · muat lagi' : 'Muat lagi',
              onPressed: ref.read(historyViewModelProvider.notifier).loadMore,
            ),
          ),
        ),
    ];
  }

  static List<List<HistoryEntry>> _days(List<HistoryEntry> entries) {
    final days = <List<HistoryEntry>>[];
    for (final entry in entries) {
      final isNewDay = days.isEmpty || !isSameDay(days.last.first.recordedAt, entry.recordedAt);
      isNewDay ? days.add([entry]) : days.last.add(entry);
    }
    return days;
  }
}

class _ConflictCard extends StatelessWidget {
  const _ConflictCard(this.conflicts);

  final List<PriceEntry> conflicts;

  @override
  Widget build(BuildContext context) {
    final tone = context.tones.danger;
    final first = conflicts.first;
    final place = first.marketName.replaceFirst(RegExp('^Pasar '), '');
    final others = conflicts.length == 1 ? '' : ' dan ${conflicts.length - 1} lainnya';
    return Pressable(
      onPressed: () => context.push(Routes.conflict(first.localId)),
      child: GlCard(
        color: tone.soft,
        borderColor: tone.border,
        shadow: const [],
        child: Row(
          spacing: AppDimens.space3,
          children: [
            Container(
              width: 40,
              height: 40,
              decoration: BoxDecoration(color: context.colors.surface, borderRadius: AppDimens.radiusSmall),
              child: Icon(LucideIcons.triangleAlert, size: 20, color: tone.ink),
            ),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    '${conflicts.length} harga perlu dicek',
                    style: context.textStyles.body.semiBold.colored(tone.ink),
                  ),
                  Text(
                    '${first.commodityName}, $place$others berbeda dengan kiriman petugas lain',
                    style: context.textStyles.body.sized(13).colored(tone.ink),
                  ),
                ],
              ),
            ),
            Icon(LucideIcons.chevronRight, size: 18, color: tone.ink),
          ],
        ),
      ),
    );
  }
}

class _EntryRow extends StatelessWidget {
  const _EntryRow({super.key, required this.entry, required this.onPressed});

  final HistoryEntry entry;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final (label, tone) = entry.pill(context);
    final time = formatTime(entry.recordedAt);
    return Pressable(
      onPressed: onPressed,
      semanticLabel:
          '${entry.commodityName}, ${formatRupiah(entry.price)}, ${entry.marketName}, $time, $label'
          '${entry.latitude == null ? ', tanpa lokasi' : ''}',
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: AppDimens.cardGap, vertical: AppDimens.space3),
        child: Row(
          spacing: AppDimens.space3,
          children: [
            _Thumbnail(entry),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                spacing: 1,
                children: [
                  Text(
                    entry.commodityName,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: context.textStyles.body.medium,
                  ),
                  Text(
                    '${entry.shortMarketName} · $time',
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: context.textStyles.caption,
                  ),
                  LocationTag(latitude: entry.latitude, longitude: entry.longitude),
                ],
              ),
            ),
            Column(
              crossAxisAlignment: CrossAxisAlignment.end,
              spacing: 6,
              children: [
                Text(formatRupiah(entry.price), style: context.textStyles.body.semiBold),
                StatusPill(label: label, tone: tone, height: 22, isLive: entry.state == EntryState.sending),
              ],
            ),
          ],
        ),
      ),
    );
  }
}

/// Built only for rows in view, so only their photos are loaded.
class _Thumbnail extends ConsumerWidget {
  const _Thumbnail(this.entry);

  final HistoryEntry entry;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final key = photoKeyOf(entry, isThumbnail: true);
    final photo = key == null ? null : ref.watch(entryPhotoProvider(key)).value;
    return ExcludeSemantics(
      child: AnimatedSwitcher(
        duration: AppMotion.of(context).colorChange,
        child: photo == null
            ? PhotoTile(state: PhotoTileState.none, size: 48, name: entry.commodityName)
            : PhotoTile(state: PhotoTileState.ready, image: MemoryImage(photo), size: 48),
      ),
    );
  }
}

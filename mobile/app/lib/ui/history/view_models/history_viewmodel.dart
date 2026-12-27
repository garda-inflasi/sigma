import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../data/repositories/auth/auth_repository.dart';
import '../../../data/repositories/history/history_repository.dart';
import '../../../data/repositories/sync/sync_repository.dart';
import '../../../domain/models/app_failure.dart';
import '../../../domain/models/history.dart';

enum HistoryTab { all, onPhone, onServer }

class HistoryState {
  const HistoryState({
    this.history = const History(),
    this.rejected,
    this.tab = HistoryTab.all,
    this.isLoadingMore = false,
    this.failure,
  });

  /// Everything, whatever the filter shows.
  final History history;

  /// Only while the list shows refused prices alone.
  final History? rejected;
  final HistoryTab tab;
  final bool isLoadingMore;

  /// Why the server did not answer the last time.
  final AppFailure? failure;

  History get _source => rejected ?? history;

  List<HistoryEntry> get shown => rejected?.entries ?? _of(tab);

  /// Older entries exist that would appear in this list.
  bool get hasMore => tab != HistoryTab.onPhone && _source.hasMore;

  /// With a plus while the server has more than was loaded.
  String count(HistoryTab tab) =>
      '${_of(tab).length}${history.hasMore && tab != HistoryTab.onPhone ? '+' : ''}';

  List<HistoryEntry> _of(HistoryTab tab) => switch (tab) {
    HistoryTab.all => history.entries,
    HistoryTab.onPhone => [
      for (final entry in history.entries)
        if (entry.isUnsent) entry,
    ],
    HistoryTab.onServer => [
      for (final entry in history.entries)
        if (!entry.isUnsent) entry,
    ],
  };
}

final historyViewModelProvider = AsyncNotifierProvider<HistoryViewModel, HistoryState>(
  HistoryViewModel.new,
  retry: (_, _) => null,
);

class HistoryViewModel extends AsyncNotifier<HistoryState> {
  HistoryRepository get _repository => ref.read(historyRepositoryProvider);

  @override
  Future<HistoryState> build() async {
    ref.watch(sessionProvider.select((session) => session.accountId));
    // The queue is the one source for what is still on this phone, so the list follows each change of it.
    ref.listen(syncQueueProvider, (previous, current) {
      final (before, after) = (previous?.value?.lastSyncedAt, current.value?.lastSyncedAt);
      after != null && before != after ? refresh().ignore() : _showCached().ignore();
    });
    final known = await _repository.cached(HistoryFilter.all);
    if (known.serverTime != null) {
      Future.microtask(refresh);
      return HistoryState(history: known);
    }
    try {
      return HistoryState(history: await _repository.load(HistoryFilter.all));
    } on AppFailure catch (failure) {
      // Prices on this phone are shown whatever the server says.
      return HistoryState(history: known, failure: failure);
    }
  }

  /// Null when it worked, otherwise what to tell the officer.
  Future<String?> refresh() async {
    try {
      final isFiltered = state.value?.rejected != null;
      final history = await _repository.load(HistoryFilter.all);
      final rejected = isFiltered ? await _repository.load(HistoryFilter.rejected) : null;
      await _show(history: history, rejected: rejected);
      return null;
    } on AppFailure catch (failure) {
      if (ref.mounted && state.value != null) _update(failure: () => failure);
      return failure.message;
    }
  }

  void select(HistoryTab tab) => _update(tab: tab, rejected: () => null, failure: () => null);

  /// Lists only what the validator refused, also what was never scrolled to.
  Future<void> showRejected() async {
    await future;
    if (!ref.mounted) return;
    try {
      final known = await _repository.cached(HistoryFilter.rejected);
      if (!ref.mounted) return;
      _update(tab: HistoryTab.onServer, rejected: () => known);
      final loaded = await _repository.load(HistoryFilter.rejected);
      await _show(rejected: loaded);
    } on AppFailure catch (failure) {
      if (ref.mounted) _update(failure: () => failure);
    }
  }

  /// Near the end of the list. Does nothing while a page is on its way.
  Future<void> loadMore() async {
    final current = state.value;
    if (current == null || current.isLoadingMore || !current.hasMore) return;
    _update(isLoadingMore: true, failure: () => null);
    try {
      if (current.rejected != null) {
        await _show(rejected: await _repository.loadMore(HistoryFilter.rejected));
      } else {
        await _show(history: await _repository.loadMore(HistoryFilter.all));
      }
    } on AppFailure catch (failure) {
      if (ref.mounted) _update(failure: () => failure);
    } finally {
      if (ref.mounted) _update(isLoadingMore: false);
    }
  }

  Future<void> _showCached() async {
    if (state.value == null) return;
    try {
      final history = await _repository.cached(HistoryFilter.all);
      if (ref.mounted) _update(history: history);
    } on AppFailure {
      // What is on the screen stays.
    }
  }

  Future<void> _show({History? history, History? rejected}) async {
    if (!ref.mounted) return;
    await future;
    if (!ref.mounted) return;
    // The filter may have been taken away while its list was on the way.
    final isFiltered = state.value?.rejected != null;
    _update(
      history: history,
      rejected: rejected == null || !isFiltered ? null : () => rejected,
      failure: () => null,
    );
  }

  void _update({
    History? history,
    History? Function()? rejected,
    HistoryTab? tab,
    bool? isLoadingMore,
    AppFailure? Function()? failure,
  }) {
    final current = state.value ?? const HistoryState();
    state = AsyncData(
      HistoryState(
        history: history ?? current.history,
        rejected: rejected == null ? current.rejected : rejected(),
        tab: tab ?? current.tab,
        isLoadingMore: isLoadingMore ?? current.isLoadingMore,
        failure: failure == null ? current.failure : failure(),
      ),
    );
  }
}

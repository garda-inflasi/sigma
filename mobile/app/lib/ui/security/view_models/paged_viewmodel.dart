import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../domain/models/account_activity.dart';
import '../../../domain/models/app_failure.dart';

class PagedList<T> {
  const PagedList(this.items, {this.nextCursor, this.isLoadingMore = false, this.problem});

  final List<T> items;
  final String? nextCursor;
  final bool isLoadingMore;

  /// Why the next page did not come.
  final String? problem;

  bool get hasMore => nextCursor != null;
}

/// A list of the server that grows while scrolling.
abstract class PagedViewModel<T> extends AsyncNotifier<PagedList<T>> {
  Future<ListPage<T>> loadPage(String? cursor);

  @override
  Future<PagedList<T>> build() async {
    final page = await loadPage(null);
    return PagedList(page.items, nextCursor: page.nextCursor);
  }

  void reload() => ref.invalidateSelf();

  Future<void> loadMore() async {
    final current = state.value;
    if (current == null || current.isLoadingMore || !current.hasMore) return;
    state = AsyncData(PagedList(current.items, nextCursor: current.nextCursor, isLoadingMore: true));
    try {
      final page = await loadPage(current.nextCursor);
      if (ref.mounted) {
        state = AsyncData(PagedList([...current.items, ...page.items], nextCursor: page.nextCursor));
      }
    } on AppFailure catch (failure) {
      if (ref.mounted) {
        state = AsyncData(PagedList(current.items, nextCursor: current.nextCursor, problem: failure.message));
      }
    }
  }
}

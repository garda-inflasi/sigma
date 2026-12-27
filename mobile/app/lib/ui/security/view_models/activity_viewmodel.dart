import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../data/repositories/security/session_repository.dart';
import '../../../domain/models/account_activity.dart';
import 'paged_viewmodel.dart';

final activityViewModelProvider = AsyncNotifierProvider.autoDispose<ActivityViewModel, PagedList<Activity>>(
  ActivityViewModel.new,
  retry: (_, _) => null,
);

class ActivityViewModel extends PagedViewModel<Activity> {
  @override
  Future<ListPage<Activity>> loadPage(String? cursor) =>
      ref.read(sessionRepositoryProvider).loadActivity(cursor: cursor);
}

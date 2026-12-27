import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../data/repositories/security/session_repository.dart';
import '../../../domain/models/account_activity.dart';
import 'paged_viewmodel.dart';

final signInHistoryViewModelProvider =
    AsyncNotifierProvider.autoDispose<SignInHistoryViewModel, PagedList<SignInEvent>>(
      SignInHistoryViewModel.new,
      retry: (_, _) => null,
    );

class SignInHistoryViewModel extends PagedViewModel<SignInEvent> {
  @override
  Future<ListPage<SignInEvent>> loadPage(String? cursor) =>
      ref.read(sessionRepositoryProvider).loadSignInHistory(cursor: cursor);
}

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../data/repositories/code_of_conduct/code_of_conduct_repository.dart';
import '../../../data/repositories/sync/sync_repository.dart';
import '../../../domain/models/app_failure.dart';
import '../../../domain/models/code_of_conduct.dart';
import '../../../domain/models/sync_overview.dart';

/// The version in force; null when there is none.
final codeOfConductViewModelProvider =
    AsyncNotifierProvider.autoDispose<CodeOfConductViewModel, CodeOfConduct?>(
      CodeOfConductViewModel.new,
      retry: (_, _) => null,
    );

class CodeOfConductViewModel extends AsyncNotifier<CodeOfConduct?> {
  @override
  Future<CodeOfConduct?> build() async {
    final repository = ref.watch(codeOfConductRepositoryProvider);
    // The server is asked first: a newer version must not be hidden by the old one.
    try {
      return await repository.load();
    } on AppFailure {
      final known = await repository.cached();
      if (known == null) rethrow;
      return known;
    }
  }

  /// Also works offline. Null when it worked, otherwise the reason.
  Future<String?> accept() async {
    final version = state.value?.version;
    if (version == null) return null;
    final repository = ref.read(codeOfConductRepositoryProvider);
    try {
      await repository.accept(version);
      if (ref.mounted) state = AsyncData(await repository.cached());
    } on AppFailure catch (failure) {
      return failure.message;
    }
    // Prices that were held back for it can go now.
    ref.read(syncRepositoryProvider).syncNow(SyncTrigger.automatic).ignore();
    return null;
  }

  void retry() => ref.invalidateSelf();
}

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../data/repositories/app_version/app_version_repository.dart';
import '../../../domain/models/app_version.dart';

final startupViewModelProvider = AsyncNotifierProvider<StartupViewModel, AppVersion>(
  StartupViewModel.new,
  retry: (_, _) => null,
);

class StartupViewModel extends AsyncNotifier<AppVersion> {
  @override
  Future<AppVersion> build() => ref.watch(appVersionRepositoryProvider).check();

  void retry() => ref.invalidateSelf();
}

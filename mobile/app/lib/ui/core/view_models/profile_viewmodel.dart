import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../data/repositories/auth/auth_repository.dart';
import '../../../data/repositories/profile/profile_repository.dart';
import '../../../domain/models/app_failure.dart';
import '../../../domain/models/officer_profile.dart';

/// Who is signed in, for every screen that shows a name. Null while it was never loaded.
final profileViewModelProvider = AsyncNotifierProvider<ProfileViewModel, OfficerProfile?>(
  ProfileViewModel.new,
  retry: (_, _) => null,
);

class ProfileViewModel extends AsyncNotifier<OfficerProfile?> {
  ProfileRepository get _repository => ref.read(profileRepositoryProvider);

  @override
  Future<OfficerProfile?> build() async {
    final accountId = ref.watch(sessionProvider.select((session) => session.accountId));
    if (accountId == null) return null;
    try {
      final known = await _repository.cached();
      if (known == null) return await _repository.load();
      Future.microtask(refresh);
      return known;
    } on AppFailure {
      return null;
    }
  }

  /// Null when it worked, otherwise what to tell the officer.
  Future<String?> refresh() async {
    try {
      final profile = await _repository.load();
      if (ref.mounted) state = AsyncData(profile);
      return null;
    } on AppFailure catch (failure) {
      return failure.isOffline ? 'Belum ada sinyal. Data terakhir ditampilkan.' : failure.message;
    }
  }

  /// Throws an [AppFailure].
  Future<void> save({required String name, required String phone}) async {
    final profile = await _repository.update(name: name, phone: phone);
    if (ref.mounted) state = AsyncData(profile);
  }
}

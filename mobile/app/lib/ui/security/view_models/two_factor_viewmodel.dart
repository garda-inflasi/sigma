import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../data/repositories/security/two_factor_repository.dart';
import '../../core/view_models/form_status.dart';
import '../../core/view_models/profile_viewmodel.dart';

/// Changes to two-factor that is already on, each confirmed with the password.
final twoFactorViewModelProvider = NotifierProvider.autoDispose<TwoFactorViewModel, FormStatus>(
  TwoFactorViewModel.new,
);

class TwoFactorViewModel extends Notifier<FormStatus> with FormSubmission {
  TwoFactorRepository get _repository => ref.read(twoFactorRepositoryProvider);

  Future<bool> disable(String password) => submit(() async {
    await _repository.disable(password);
    await ref.read(profileViewModelProvider.notifier).refresh();
  });

  /// Null when refused.
  Future<List<String>?> createBackupCodes(String password) async {
    List<String>? codes;
    await submit(() async {
      codes = await _repository.createBackupCodes(password);
      await ref.read(profileViewModelProvider.notifier).refresh();
    });
    return codes;
  }
}

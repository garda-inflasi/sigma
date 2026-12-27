import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../data/repositories/auth/auth_repository.dart';
import '../../../domain/models/password_rules.dart';
import '../../core/view_models/form_status.dart';

final resetPasswordViewModelProvider = NotifierProvider.autoDispose<ResetPasswordViewModel, FormStatus>(
  ResetPasswordViewModel.new,
);

class ResetPasswordViewModel extends Notifier<FormStatus> with FormSubmission {
  Future<bool> save(String linkToken, PasswordRules password) async {
    if (!password.isMet) {
      reject('Kata sandi baru belum memenuhi syarat');
      return false;
    }
    return submit(() => ref.read(authRepositoryProvider).resetPassword(linkToken, password.password));
  }
}

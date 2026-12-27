import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../data/repositories/auth/auth_repository.dart';
import '../../../domain/models/password_rules.dart';
import '../../core/view_models/form_status.dart';

final requiredPasswordViewModelProvider = NotifierProvider.autoDispose<RequiredPasswordViewModel, FormStatus>(
  RequiredPasswordViewModel.new,
);

class RequiredPasswordViewModel extends Notifier<FormStatus> with FormSubmission {
  Future<bool> save(String currentPassword, PasswordRules password) async {
    if (currentPassword.isEmpty) {
      reject('Isi kata sandi lama dulu', code: 'PASSWORD_LAMA_SALAH');
      return false;
    }
    if (!password.isMet) {
      reject('Kata sandi baru belum memenuhi syarat');
      return false;
    }
    return submit(() => ref.read(authRepositoryProvider).changePassword(currentPassword, password.password));
  }
}

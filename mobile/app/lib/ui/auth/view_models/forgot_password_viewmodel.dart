import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../data/repositories/auth/auth_repository.dart';
import '../../core/view_models/form_status.dart';

final forgotPasswordViewModelProvider = NotifierProvider.autoDispose<ForgotPasswordViewModel, FormStatus>(
  ForgotPasswordViewModel.new,
);

class ForgotPasswordViewModel extends Notifier<FormStatus> with FormSubmission {
  Future<bool> send(String email) async {
    if (!email.trim().contains('@')) {
      reject('Isi email dulu.');
      return false;
    }
    return submit(() => ref.read(authRepositoryProvider).requestPasswordReset(email));
  }
}

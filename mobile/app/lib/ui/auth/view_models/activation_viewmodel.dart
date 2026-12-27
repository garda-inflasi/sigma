import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../data/repositories/auth/auth_repository.dart';
import '../../../domain/models/password_rules.dart';
import '../../core/view_models/form_status.dart';
import 'sign_in_viewmodel.dart';

final activationViewModelProvider = NotifierProvider.autoDispose<ActivationViewModel, FormStatus>(
  ActivationViewModel.new,
);

class ActivationViewModel extends Notifier<FormStatus> with FormSubmission {
  /// Greeting, or null when refused.
  Future<String?> activate(String invitationToken, PasswordRules password) async {
    if (!password.isMet) {
      reject('Kata sandi baru belum memenuhi syarat');
      return null;
    }
    var greeting = '';
    final isAccepted = await submit(() async {
      greeting = greetingFor(
        await ref.read(authRepositoryProvider).activateAccount(invitationToken, password.password),
      );
    });
    return isAccepted ? greeting : null;
  }
}

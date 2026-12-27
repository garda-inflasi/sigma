import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../data/repositories/auth/auth_repository.dart';
import '../../../domain/models/app_failure.dart';
import '../../../domain/models/session_state.dart';
import '../../core/view_models/form_status.dart';
import 'sign_in_viewmodel.dart';

enum TwoFactorStep { refused, expired, signedIn }

final twoFactorViewModelProvider = NotifierProvider.autoDispose<TwoFactorViewModel, FormStatus>(
  TwoFactorViewModel.new,
);

class TwoFactorViewModel extends Notifier<FormStatus> with FormSubmission {
  SignedIn? _session;

  String get greeting => greetingFor(_session);

  Future<TwoFactorStep> verify(String code, {required bool isBackupCode}) async {
    if (isBackupCode ? code.trim().isEmpty : code.length != 6) {
      reject(isBackupCode ? 'Isi kode cadangan dulu.' : 'Kode harus 6 digit');
      return TwoFactorStep.refused;
    }
    var isExpired = false;
    final isAccepted = await submit(
      () async =>
          _session = await ref.read(authRepositoryProvider).verifyTwoFactor(code, isBackupCode: isBackupCode),
      onFailure: (failure) {
        isExpired = failure.action is OpenScreen;
        if (isExpired) ref.read(signInViewModelProvider.notifier).reject(failure.message);
        return isExpired;
      },
    );
    if (isAccepted) return TwoFactorStep.signedIn;
    return isExpired ? TwoFactorStep.expired : TwoFactorStep.refused;
  }

  void cancel() => ref.read(authRepositoryProvider).cancelTwoFactor();
}

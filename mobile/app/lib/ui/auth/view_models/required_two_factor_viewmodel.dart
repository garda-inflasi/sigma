import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../data/repositories/auth/auth_repository.dart';
import '../../../domain/models/two_factor_setup.dart';
import '../../core/view_models/form_status.dart';

/// Key for the authenticator; a new one each time the screen opens.
final twoFactorSetupProvider = FutureProvider.autoDispose<TwoFactorSetup>(
  (ref) => ref.watch(authRepositoryProvider).setUpTwoFactor(),
  retry: (_, _) => null,
);

final requiredTwoFactorViewModelProvider =
    NotifierProvider.autoDispose<RequiredTwoFactorViewModel, FormStatus>(RequiredTwoFactorViewModel.new);

class RequiredTwoFactorViewModel extends Notifier<FormStatus> with FormSubmission {
  AuthRepository get _auth => ref.read(authRepositoryProvider);

  /// Backup codes, or null when refused.
  Future<List<String>?> confirm(String code) async {
    if (code.length != 6) {
      reject('Kode harus 6 digit');
      return null;
    }
    List<String>? codes;
    await submit(() async => codes = await _auth.confirmTwoFactor(code));
    return codes;
  }

  void finish() => _auth.finishTwoFactorSetup();

  Future<void> openAuthenticator(String otpauthUrl) => _auth.openAuthenticator(otpauthUrl);
}

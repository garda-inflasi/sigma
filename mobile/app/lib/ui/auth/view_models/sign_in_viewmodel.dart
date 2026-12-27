import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../data/repositories/auth/auth_repository.dart';
import '../../../domain/models/session_state.dart';
import '../../core/view_models/form_status.dart';

enum SignInStep { refused, needsCode, signedIn }

final signInViewModelProvider = NotifierProvider.autoDispose<SignInViewModel, FormStatus>(
  SignInViewModel.new,
);

class SignInViewModel extends Notifier<FormStatus> with FormSubmission {
  AuthRepository get _auth => ref.read(authRepositoryProvider);

  /// Email of the last try, for the code screen.
  String email = '';
  SignedIn? _session;

  Future<String?> lastEmail() => _auth.lastEmail();

  Future<SignInStep> signIn(String enteredEmail, String password) async {
    email = enteredEmail.trim();
    if (email.isEmpty || password.isEmpty) {
      reject('Isi email dan kata sandi terlebih dulu.');
      return SignInStep.refused;
    }
    if (!RegExp(r'^[^@\s]+@[^@\s]+\.[^@\s]+$').hasMatch(email)) {
      reject('Format email belum benar.');
      return SignInStep.refused;
    }
    final isAccepted = await submit(
      () async => _session = await _auth.signIn(email, password),
      offlineMessage: 'Belum ada sinyal. Masuk pertama kali butuh jaringan.',
    );
    if (!isAccepted) return SignInStep.refused;
    return _session == null ? SignInStep.needsCode : SignInStep.signedIn;
  }

  String get greeting => greetingFor(_session);
}

/// Shown once after signing in. Empty while the account still has to do something first.
String greetingFor(SignedIn? session) =>
    session == null || session.requiredAction != null ? '' : 'Halo, ${session.firstName}. Selamat bertugas!';

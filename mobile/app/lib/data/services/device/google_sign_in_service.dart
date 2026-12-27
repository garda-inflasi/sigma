import 'dart:io';

import 'package:google_sign_in_android/google_sign_in_android.dart';
import 'package:google_sign_in_platform_interface/google_sign_in_platform_interface.dart';

import '../../../config/app_config.dart';

/// Google could not say who this is, for another reason than the officer's choice.
class GoogleSignInFailed implements Exception {
  const GoogleSignInFailed();
}

/// The account picker of Android. iOS follows once Apple's rule about equal choices is settled (decision K8); until
/// then the iOS app does not even contain the library of Google, which also clashes with the one of Firebase.
class GoogleSignInService {
  const GoogleSignInService();

  bool get isConfigured => Platform.isAndroid && AppConfig.googleServerClientId.isNotEmpty;

  /// Proof for the server, bound to [nonce]. Null when the officer closed the picker.
  Future<String?> requestIdToken(String nonce) async {
    final google = GoogleSignInAndroid();
    try {
      await google.init(InitParameters(serverClientId: AppConfig.googleServerClientId, nonce: nonce));
      final account = await google.authenticate(const AuthenticateParameters());
      final idToken = account.authenticationTokens.idToken;
      // Nothing is kept: phones are shared, so the next officer chooses again.
      await google.signOut(const SignOutParams());
      return idToken ?? (throw const GoogleSignInFailed());
    } on GoogleSignInException catch (error) {
      if (error.code == GoogleSignInExceptionCode.canceled ||
          error.code == GoogleSignInExceptionCode.interrupted) {
        return null;
      }
      // Its description may name the account, so it goes nowhere.
      throw const GoogleSignInFailed();
    }
  }
}

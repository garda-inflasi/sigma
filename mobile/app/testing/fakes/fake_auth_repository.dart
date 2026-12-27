import 'dart:async';

import 'package:garda_lapangan/data/repositories/auth/auth_repository.dart';
import 'package:garda_lapangan/domain/models/app_failure.dart';
import 'package:garda_lapangan/domain/models/session_state.dart';
import 'package:garda_lapangan/domain/models/two_factor_setup.dart';

class FakeAuthRepository implements AuthRepository {
  FakeAuthRepository([this.session = const SignedOut()]);

  @override
  SessionState session;

  /// Thrown by the next call that asks the server.
  AppFailure? failure;

  /// Answer of a sign-in; null asks for a code first.
  SignedIn? accepted = const SignedIn('a', accountName: 'Aulia Rahman');
  SignedIn afterCode = const SignedIn('a', accountName: 'Aulia Rahman');
  String? email;
  SignedIn? _behindLock;
  bool isGoogleOffered = false;
  bool isGoogleCancelled = false;
  final calls = <String>[];
  final sessions = StreamController<SessionState>.broadcast();
  final notices = StreamController<SessionNotice>.broadcast();

  void _call(String call) {
    calls.add(call);
    if (failure case final failure?) {
      this.failure = null;
      throw failure;
    }
  }

  SignedIn? _open(SignedIn? result) {
    if (result != null) sessions.add(session = result);
    return result;
  }

  @override
  Future<SessionState> restoreSession() async => session;
  @override
  Stream<SessionState> watchSession() => sessions.stream;
  @override
  Stream<SessionNotice> watchNotices() => notices.stream;
  @override
  Future<String?> lastEmail() async => email;

  @override
  Future<SignedIn?> signIn(String email, String password) async {
    _call('signIn $email $password');
    return _open(accepted);
  }

  @override
  Future<SignedIn?> verifyTwoFactor(String code, {required bool isBackupCode}) async {
    _call(isBackupCode ? 'backup $code' : 'code $code');
    return _open(afterCode);
  }

  @override
  Future<bool> isGoogleAvailable() async => isGoogleOffered;

  @override
  Future<SignedIn?> signInWithGoogle() async {
    if (isGoogleCancelled) throw const SignInCancelled();
    _call('google');
    return _open(accepted);
  }

  @override
  void cancelTwoFactor() => calls.add('cancel');
  @override
  Future<void> requestPasswordReset(String email) async => _call('forgot $email');
  @override
  Future<void> resetPassword(String linkToken, String password) async => _call('reset $linkToken');

  @override
  Future<SignedIn?> activateAccount(String invitationToken, String password) async {
    _call('activate $invitationToken');
    return _open(accepted);
  }

  @override
  Future<void> changePassword(String currentPassword, String newPassword) async {
    _call('change $currentPassword $newPassword');
    _open(const SignedIn('a'));
  }

  @override
  Future<TwoFactorSetup> setUpTwoFactor() async {
    _call('setup');
    return const TwoFactorSetup(
      secret: 'JBSWY3DPEHPK3PXP',
      otpauthUrl: 'otpauth://totp/x?secret=JBSWY3DPEHPK3PXP',
    );
  }

  @override
  Future<List<String>> confirmTwoFactor(String code) async {
    _call('confirm $code');
    return const ['7K2M-9QXT', '4HJD-2WPL'];
  }

  @override
  void finishTwoFactorSetup() => _open(const SignedIn('a'));
  @override
  Future<void> openAuthenticator(String otpauthUrl) async => calls.add('open');

  @override
  void lock() {
    calls.add('lock');
    if (session case final SignedIn open) {
      _behindLock = open;
      sessions.add(session = SessionLocked(open.accountId));
    }
  }

  @override
  void unlock() {
    calls.add('unlock');
    _open(_behindLock);
  }

  @override
  Future<void> eraseLocalData() async {
    _call('erase');
    sessions.add(session = const SignedOut());
  }

  @override
  Future<void> signOut({required bool discardQueue}) async {
    _call(discardQueue ? 'signOut discard' : 'signOut');
    sessions.add(session = const SignedOut());
  }

  @override
  Future<void> signOutEverywhere({required bool discardQueue}) async {
    _call(discardQueue ? 'signOutEverywhere discard' : 'signOutEverywhere');
    sessions.add(session = const SignedOut());
  }
}

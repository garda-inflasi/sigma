import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../domain/models/app_failure.dart';
import '../../../domain/models/session_state.dart';
import '../../../domain/models/two_factor_setup.dart';
import '../../services/device/google_sign_in_service.dart';
import '../../services/device/link_service.dart';
import '../../services/sdk/generated/api/auth.dart' as sdk;
import '../../services/sdk/generated/api/sdk.dart';
import '../../services/sdk/sdk_service.dart';

abstract interface class AuthRepository {
  /// As last seen by [restoreSession] or [watchSession].
  SessionState get session;

  /// Works offline.
  Future<SessionState> restoreSession();

  /// Every change after [restoreSession], whoever caused it.
  Stream<SessionState> watchSession();

  Stream<SessionNotice> watchNotices();

  /// Email of the last sign-in on this phone.
  Future<String?> lastEmail();

  /// Null when [verifyTwoFactor] comes next.
  Future<SignedIn?> signIn(String email, String password);

  Future<SignedIn?> verifyTwoFactor(String code, {required bool isBackupCode});

  void cancelTwoFactor();

  /// Succeeds for an unknown address too.
  Future<void> requestPasswordReset(String email);

  /// [linkToken] comes from the link in the email. Signing in comes next.
  Future<void> resetPassword(String linkToken, String password);

  Future<SignedIn?> activateAccount(String invitationToken, String password);

  /// Every other device is signed out.
  Future<void> changePassword(String currentPassword, String newPassword);

  Future<TwoFactorSetup> setUpTwoFactor();

  /// Returns the backup codes, which are shown once. [finishTwoFactorSetup] opens the rest of the app.
  Future<List<String>> confirmTwoFactor(String code);

  void finishTwoFactorSetup();

  Future<void> openAuthenticator(String otpauthUrl);

  /// Hides everything until [unlock]. The session itself stays, so background sync goes on.
  void lock();

  /// Only after the phone has checked who is holding it.
  void unlock();

  /// Whether this phone and the server can both sign in with Google.
  Future<bool> isGoogleAvailable();

  /// Null when a two-factor code is needed. Throws [SignInCancelled] when the officer closed the picker.
  Future<SignedIn?> signInWithGoogle();

  /// Works offline. [discardQueue] deletes the prices of this account that were not sent.
  Future<void> signOut({required bool discardQueue});

  /// Needs a signal; without it nothing is deleted either.
  Future<void> signOutEverywhere({required bool discardQueue});

  /// Deletes the database, photos, keys and session of this account. Works offline.
  Future<void> eraseLocalData();
}

/// The officer changed their mind, which is not an error.
class SignInCancelled implements Exception {
  const SignInCancelled();
}

final authRepositoryProvider = Provider<AuthRepository>((ref) {
  final repository = SdkAuthRepository(
    () => ref.read(sdkProvider.future),
    const LinkService(),
    const GoogleSignInService(),
  );
  ref.onDispose(repository.dispose);
  return repository;
});

/// Who is signed in, for everything that belongs to one account.
final sessionProvider = NotifierProvider<SessionNotifier, SessionState>(SessionNotifier.new);

class SessionNotifier extends Notifier<SessionState> {
  @override
  SessionState build() {
    final auth = ref.watch(authRepositoryProvider);
    final changes = auth.watchSession().listen((session) => state = session);
    ref.onDispose(changes.cancel);
    return auth.session;
  }
}

class SdkAuthRepository implements AuthRepository {
  SdkAuthRepository(this._openSdk, this._links, this._google);

  /// Signing out never waits longer than this for the server.
  static const _pushRemovalLimit = Duration(seconds: 3);

  final Future<Sdk> Function() _openSdk;
  final LinkService _links;
  final GoogleSignInService _google;
  final _sessions = StreamController<SessionState>.broadcast();
  final _notices = StreamController<SessionNotice>.broadcast();
  StreamSubscription<AppEvent>? _events;
  SessionState _session = const SignedOut();
  SignedIn? _afterSetup;

  /// Comes back with [unlock].
  SignedIn? _behindLock;

  void dispose() {
    _events?.cancel();
    _sessions.close();
    _notices.close();
  }

  @override
  SessionState get session => _session;

  @override
  Stream<SessionState> watchSession() => _sessions.stream;

  @override
  Stream<SessionNotice> watchNotices() => _notices.stream;

  @override
  Future<SessionState> restoreSession() => guardSdk(() async {
    final sdk = await _openSdk();
    _events ??= sdk.watchEvents().listen(_onEvent);
    // Sessions that were signed out offline.
    sdk.revokePendingSessions().ignore();
    final session = await sdk.restoreSession();
    return _session = session == null ? const SignedOut() : _convert(session);
  });

  @override
  Future<String?> lastEmail() async => (await _openSdk()).lastEmail();

  @override
  Future<SignedIn?> signIn(String email, String password) =>
      _open((sdk) => sdk.signIn(email: email, password: password));

  @override
  Future<SignedIn?> verifyTwoFactor(String code, {required bool isBackupCode}) =>
      _open((sdk) => sdk.verifyTwoFactor(code: code, isBackupCode: isBackupCode));

  @override
  Future<bool> isGoogleAvailable() async =>
      _google.isConfigured && await guardSdk(() async => (await _openSdk()).isGoogleSignInAvailable());

  @override
  Future<SignedIn?> signInWithGoogle() async {
    final challenge = await guardSdk(() async => (await _openSdk()).startGoogleSignIn());
    final String? idToken;
    try {
      idToken = await _google.requestIdToken(challenge.nonce);
    } on GoogleSignInFailed {
      throw const AppFailure('Google belum bisa dipakai di HP ini. Masuk dengan email dan kata sandi.');
    }
    if (idToken == null) throw const SignInCancelled();
    return _open((sdk) => sdk.signInWithGoogle(idToken: idToken!, state: challenge.state));
  }

  @override
  void cancelTwoFactor() => _openSdk().then((sdk) => sdk.cancelTwoFactor()).ignore();

  @override
  Future<void> requestPasswordReset(String email) =>
      guardSdk(() async => (await _openSdk()).requestPasswordReset(email: email));

  @override
  Future<void> resetPassword(String linkToken, String password) =>
      guardSdk(() async => (await _openSdk()).resetPassword(linkToken: linkToken, password: password));

  @override
  Future<SignedIn?> activateAccount(String invitationToken, String password) =>
      _open((sdk) => sdk.activateAccount(invitationToken: invitationToken, password: password));

  @override
  Future<void> changePassword(String currentPassword, String newPassword) =>
      _open((sdk) => sdk.changePassword(currentPassword: currentPassword, newPassword: newPassword));

  @override
  Future<TwoFactorSetup> setUpTwoFactor() => guardSdk(() async {
    final setup = await (await _openSdk()).setUpTwoFactor();
    return TwoFactorSetup(secret: setup.secret, otpauthUrl: setup.otpauthUrl);
  });

  @override
  Future<List<String>> confirmTwoFactor(String code) => guardSdk(() async {
    final confirmation = await (await _openSdk()).confirmTwoFactor(code: code);
    _afterSetup = _convert(confirmation.session);
    return confirmation.backupCodes;
  });

  @override
  void finishTwoFactorSetup() {
    if (_afterSetup case final session?) _publish(session);
    _afterSetup = null;
  }

  @override
  Future<void> openAuthenticator(String otpauthUrl) => _links.open(otpauthUrl);

  @override
  Future<void> signOut({required bool discardQueue}) => guardSdk(() async {
    final sdk = await _openSdk();
    await _removePushToken(sdk);
    await sdk.signOut(discardQueue: discardQueue);
    _publish(const SignedOut());
    sdk.revokePendingSessions().ignore();
  });

  /// Best effort: ending the session stops the notifications too.
  Future<void> _removePushToken(Sdk sdk) async {
    try {
      await sdk.removePushToken().timeout(_pushRemovalLimit);
    } on Exception {
      // Without a signal, or too slow.
    }
  }

  @override
  Future<void> signOutEverywhere({required bool discardQueue}) => guardSdk(() async {
    await (await _openSdk()).signOutEverywhere(discardQueue: discardQueue);
    _publish(const SignedOut());
  });

  @override
  Future<void> eraseLocalData() => guardSdk(() async {
    await (await _openSdk()).eraseLocalData();
    _publish(const SignedOut());
  });

  @override
  void lock() {
    if (_session case final SignedIn session) {
      _behindLock = session;
      _publish(SessionLocked(session.accountId));
    }
  }

  @override
  void unlock() {
    if ((_session, _behindLock) case (SessionLocked(), final session?)) _publish(session);
  }

  Future<SignedIn?> _open(Future<sdk.Session?> Function(Sdk sdk) call) => guardSdk(() async {
    final session = await call(await _openSdk());
    if (session == null) return null;
    final signedIn = _convert(session);
    _publish(signedIn);
    return signedIn;
  });

  void _publish(SessionState session) => _sessions.add(_session = session);

  void _onEvent(AppEvent event) {
    switch (event) {
      case AppEvent_SessionEnded():
        _publish(const SignedOut());
        _notices.add(SessionNotice.ended);
      case AppEvent_ActionRequired(:final field0):
        final action = _convertAction(field0);
        switch (_session) {
          case SignedIn(:final accountId):
            _publish(SignedIn(accountId, requiredAction: action));
          case SessionLocked(:final accountId):
            _behindLock = SignedIn(accountId, requiredAction: action);
          case SignedOut():
            break;
        }
      case AppEvent_LocalDataLost():
        _notices.add(SessionNotice.localDataLost);
      case AppEvent_UpdateRequired() || AppEvent_ConnectionChanged():
        break;
    }
  }

  SignedIn _convert(sdk.Session session) => SignedIn(
    session.accountId,
    accountName: session.accountName,
    requiredAction: switch (session.requiredAction) {
      final action? => _convertAction(action),
      null => null,
    },
  );

  RequiredAction _convertAction(sdk.RequiredAction action) => switch (action) {
    sdk.RequiredAction.changePassword => RequiredAction.changePassword,
    sdk.RequiredAction.enableTwoFactor => RequiredAction.enableTwoFactor,
  };
}

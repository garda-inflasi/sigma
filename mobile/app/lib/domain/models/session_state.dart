/// Step the server demands before it opens anything else.
enum RequiredAction { changePassword, enableTwoFactor }

/// Whether someone is signed in on this phone.
sealed class SessionState {
  const SessionState();

  /// Whose data this phone shows, locked or not.
  String? get accountId => null;
}

class SignedOut extends SessionState {
  const SignedOut();
}

/// Signed in, but hidden behind the app lock.
class SessionLocked extends SessionState {
  const SessionLocked(this.accountId);

  @override
  final String accountId;
}

class SignedIn extends SessionState {
  const SignedIn(this.accountId, {this.accountName, this.requiredAction});

  @override
  final String accountId;

  /// Only known right after signing in.
  final String? accountName;

  /// Closes every other screen.
  final RequiredAction? requiredAction;

  String? get firstName => accountName?.trim().split(RegExp(r'\s+')).first;
}

/// Something about the session that the officer did not do themselves.
enum SessionNotice {
  /// The server no longer accepts the session.
  ended,

  /// The old data on this phone could not be read any more.
  localDataLost,
}

/// What the app should do about a failure.
sealed class FailureAction {
  const FailureAction();
}

class ShowMessage extends FailureAction {
  const ShowMessage();
}

/// Safe to try again.
class OfferRetry extends FailureAction {
  const OfferRetry();
}

/// [name] is the screen name of the contract, e.g. `ganti-sandi`.
class OpenScreen extends FailureAction {
  const OpenScreen(this.name);

  final String name;
}

/// A failure whose [message] can be shown to the user.
class AppFailure implements Exception {
  const AppFailure(
    this.message, {
    this.action = const ShowMessage(),
    this.code,
    this.requestId,
    this.retryAfterSeconds,
    this.isOffline = false,
  });

  final String message;
  final FailureAction action;

  /// Code of the server; null when the failure happened on the phone.
  final String? code;

  /// Shown in the details, for support.
  final String? requestId;
  final int? retryAfterSeconds;

  /// The server was not reached at all.
  final bool isOffline;

  @override
  String toString() => 'AppFailure($code, $requestId)';
}

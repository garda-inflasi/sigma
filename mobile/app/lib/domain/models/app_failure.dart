/// A failure whose [message] can be shown to the user.
class AppFailure implements Exception {
  const AppFailure(this.message);

  final String message;
}

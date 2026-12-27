enum EmailLinkKind { resetPassword, activation }

/// A link from an email of the server that this app may open.
class EmailLink {
  const EmailLink._(this.kind, this.token);

  final EmailLinkKind kind;

  /// Lets its owner set a password, so it never goes into an address, a log or a history.
  final String token;

  static final _token = RegExp(r'^[A-Za-z0-9._~-]{16,512}$');

  /// Null for anything but exactly the two pages of [host] with their one parameter.
  static EmailLink? parse(Uri link, {required String host}) {
    final kind = switch (link.path) {
      '/reset-password' => EmailLinkKind.resetPassword,
      '/aktivasi' => EmailLinkKind.activation,
      _ => null,
    };
    final isOurs =
        host.isNotEmpty &&
        link.scheme == 'https' &&
        link.host == host &&
        link.port == 443 &&
        link.userInfo.isEmpty &&
        !link.hasFragment;
    if (kind == null || !isOurs) return null;
    if (link.queryParametersAll case {'token': [final token]} when link.queryParametersAll.length == 1) {
      return _token.hasMatch(token) ? EmailLink._(kind, token) : null;
    }
    return null;
  }

  @override
  String toString() => 'EmailLink(${kind.name})';
}

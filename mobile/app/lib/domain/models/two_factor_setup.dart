/// What an authenticator app needs. Shown once and never stored.
class TwoFactorSetup {
  const TwoFactorSetup({required this.secret, required this.otpauthUrl});

  final String secret;
  final String otpauthUrl;

  /// In groups of four, easier to type.
  String get groupedSecret => secret.replaceAllMapped(RegExp('.{4}(?!\$)'), (match) => '${match[0]} ');
}

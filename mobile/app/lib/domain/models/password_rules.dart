/// Rules for a new password: those of the server, and at least 12 characters (KD1).
class PasswordRules {
  const PasswordRules(this.password, this.confirmation);

  static const minLength = 12;

  /// The server ignores what comes after this.
  static const maxLength = 72;

  final String password;
  final String confirmation;

  bool get isLongEnough => password.length >= minLength;
  bool get hasBothCases => password.contains(RegExp('[A-Z]')) && password.contains(RegExp('[a-z]'));
  bool get hasDigit => password.contains(RegExp('[0-9]'));
  bool get isConfirmed => password.isNotEmpty && password == confirmation;
  bool get isMet => isLongEnough && hasBothCases && hasDigit && isConfirmed;

  /// 0 when empty, otherwise 1 to 4.
  int get score {
    if (password.isEmpty) return 0;
    final met = [isLongEnough, hasBothCases, hasDigit, password.length >= 16].where((rule) => rule).length;
    return met < 1 ? 1 : met;
  }
}

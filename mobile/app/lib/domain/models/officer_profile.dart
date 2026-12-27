import 'initials.dart';

class OfficerProfile {
  const OfficerProfile({
    required this.name,
    this.email = '',
    this.phone,
    this.role = '',
    this.regencyCode,
    this.regencyName,
    this.mayRecord = true,
    this.isTwoFactorOn = false,
    this.isTwoFactorRequired = false,
    this.backupCodesLeft,
  });

  final String name;
  final String email;

  /// As stored by the server, e.g. `+6281266774410`.
  final String? phone;
  final String role;
  final String? regencyCode;
  final String? regencyName;

  /// Whether this account records prices. Only then it has a performance.
  final bool mayRecord;
  final bool isTwoFactorOn;

  /// Demanded for this account, so it cannot be switched off.
  final bool isTwoFactorRequired;
  final int? backupCodesLeft;

  String get firstName => name.trim().split(RegExp(r'\s+')).first;

  String get initials => initialsOf(name);

  /// Digits after the country code.
  String get localPhone => (phone ?? '').replaceAll(RegExp(r'\D'), '').replaceFirst(RegExp('^62'), '');
}

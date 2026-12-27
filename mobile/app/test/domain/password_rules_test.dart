import 'package:flutter_test/flutter_test.dart';
import 'package:garda_lapangan/domain/models/password_rules.dart';

void main() {
  test('the rules follow the server and ask for 12 characters', () {
    for (final (password, score, isMet) in [
      ('', 0, false),
      ('abc', 1, false),
      ('abcdefghijkl', 1, false),
      ('Abcdefghijkl', 2, false),
      // A symbol does not replace the digit.
      ('Abcdefghijk!', 2, false),
      ('Abcdefghijk1', 3, true),
      ('Abcdefghijklmno1', 4, true),
    ]) {
      final rules = PasswordRules(password, password);
      expect((rules.score, rules.isMet), (score, isMet), reason: password);
    }
    expect(const PasswordRules('Abcdefghijk1', 'x').isMet, isFalse);
  });
}

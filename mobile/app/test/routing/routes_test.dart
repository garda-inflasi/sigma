import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:garda_lapangan/routing/routes.dart';

void main() {
  test('every screen named by an error of the contract has an address', () {
    final contract = jsonDecode(File('../../openapi/mobile.json').readAsStringSync()) as Map<String, dynamic>;
    final codes = (contract['components'] as Map<String, dynamic>)['x-kode-galat'] as List<dynamic>;
    final screens = {for (final code in codes) (code as Map<String, dynamic>)['layar'] as String?}
      ..remove(null);
    expect(screens, isNotEmpty);
    for (final screen in screens) {
      expect(Routes.forContractScreen(screen!), isNotNull, reason: screen);
    }
    expect(Routes.forContractScreen('layar-baru'), isNull);
  });
}

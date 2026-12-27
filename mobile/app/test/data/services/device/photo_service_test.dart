import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:garda_lapangan/data/services/device/photo_service.dart';

void main() {
  test('a photo is judged by its content, not its name', () {
    bool isSupported(List<int> bytes) => PhotoService.isSupported(Uint8List.fromList(bytes));
    expect(isSupported([0xFF, 0xD8, 0xFF, 0xE0]), isTrue);
    expect(isSupported([0x89, ...'PNG'.codeUnits, 13, 10]), isTrue);
    expect(isSupported('RIFF0000WEBP'.codeUnits), isTrue);
    expect(isSupported([0, 0, 0, 24, ...'ftypheic'.codeUnits]), isTrue);
    expect(isSupported([0, 0, 0, 24, ...'ftypmp42'.codeUnits]), isFalse);
    expect(isSupported('%PDF-1.7'.codeUnits), isFalse);
    expect(isSupported([]), isFalse);
  });
}

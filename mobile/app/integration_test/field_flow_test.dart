import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:garda_lapangan/data/services/device/photo_service.dart';
import 'package:garda_lapangan/main.dart' as app;
import 'package:garda_lapangan/ui/core/ui/floating_nav.dart';
import 'package:garda_lapangan/ui/core/ui/gl_button.dart';
import 'package:garda_lapangan/ui/tasks/widgets/task_detail_sheet.dart';
import 'package:integration_test/integration_test.dart';

import '../testing/finders.dart';

/// A 12 MP photo, taken sideways, with a GPS position in its EXIF.
const _photo = String.fromEnvironment('TEST_PHOTO');
const _email = String.fromEnvironment('TEST_EMAIL');
const _password = String.fromEnvironment('TEST_PASSWORD');
const _market = String.fromEnvironment('TEST_MARKET');

/// Address that cuts and restores the line to the server.
const _line = String.fromEnvironment('TEST_LINE');

/// The real app, SDK and server. Started by `scripts/uji/app_mobile.py`, which also checks what the server stored.
void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  Future<void> waitFor(WidgetTester tester, Finder finder, {int seconds = 20}) async {
    final end = DateTime.now().add(Duration(seconds: seconds));
    while (finder.evaluate().isEmpty) {
      if (DateTime.now().isAfter(end)) fail('$finder did not appear');
      await tester.pump(const Duration(milliseconds: 100));
    }
    // Lets a sheet or page finish moving before it is tapped.
    await tester.pump(const Duration(milliseconds: 500));
  }

  Future<void> tapWhenThere(WidgetTester tester, Finder finder, {int seconds = 20}) async {
    await waitFor(tester, finder, seconds: seconds);
    await tester.tap(finder);
    await tester.pump(const Duration(milliseconds: 100));
  }

  Future<void> setLine({required bool isOpen}) async {
    final client = HttpClient();
    final request = await client.getUrl(Uri.parse('$_line/${isOpen ? 'open' : 'cut'}'));
    await (await request.close()).drain<void>();
    client.close();
  }

  testWidgets('H5: a photo becomes upright, small and anonymous', (tester) async {
    final photo = await const PhotoService().compress(_photo);
    final bytes = await File(photo.path).readAsBytes();
    final image = await decodeImageFromList(bytes);
    expect((image.width, image.height), (960, 1280));
    expect(photo.sizeBytes, allOf(bytes.length, lessThanOrEqualTo(900 * 1000)));
    expect(photo.originalSizeBytes, greaterThan(photo.sizeBytes));
    // The phone writes its own small EXIF block; what matters is that the position is not in it.
    expect(String.fromCharCodes(bytes), isNot(contains('UJI-GPS')));
    await File(photo.path).delete();
  });

  testWidgets('task, checklist, input, saving offline, sheet again, sync', (tester) async {
    app.main();
    await waitFor(tester, find.byType(TextField));
    await tester.enterText(find.byType(TextField).first, _email);
    await tester.enterText(find.byType(TextField).last, _password);
    await tapWhenThere(tester, button('Masuk'));
    await waitFor(tester, find.byType(FloatingNav), seconds: 30);

    await tapWhenThere(tester, find.text(_market));
    final next = find.byWidgetPredicate(
      (widget) => widget is GlButton && widget.label.startsWith('Isi berikutnya'),
    );
    final save = find.byWidgetPredicate(
      (widget) => widget is GlButton && const {'Kirim harga', 'Simpan ke perangkat'}.contains(widget.label),
    );

    Future<void> record(String digits) async {
      await tapWhenThere(tester, next);
      await waitFor(tester, save);
      for (final digit in digits.split('')) {
        await tester.tap(find.bySemanticsLabel(digit));
        await tester.pump(const Duration(milliseconds: 50));
      }
      await tester.tap(save);
      await tester.pump(const Duration(milliseconds: 600));
    }

    await record('13500');
    // Asked once, before the first price; saving goes on by itself.
    final accept = button('Setuju & simpan harga');
    if (accept.evaluate().isNotEmpty) {
      await tapWhenThere(tester, find.text('Saya telah membaca dan menyetujui'));
      await tapWhenThere(tester, accept);
    }
    await waitFor(tester, find.byType(TaskDetailSheet));
    await waitFor(tester, find.text('2 belum diisi'));

    await setLine(isOpen: false);
    await record('42000');
    await waitFor(tester, find.byType(TaskDetailSheet));
    await waitFor(tester, find.text('1 belum diisi'));
    await record('63000');
    await waitFor(tester, find.text('Semua terisi'));
    await waitFor(tester, find.text('Tersimpan di HP · belum terkirim'));
    await tapWhenThere(tester, button('Tandai tugas selesai'));
    await waitFor(tester, find.textContaining('Offline · 2'));

    await setLine(isOpen: true);
    // Nobody presses a button: the app notices by itself that the server answers again.
    await waitFor(tester, find.text('Semua terkirim'), seconds: 60);
    await waitFor(tester, find.text('Tuntas'));
  }, timeout: const Timeout(Duration(minutes: 4)));
}

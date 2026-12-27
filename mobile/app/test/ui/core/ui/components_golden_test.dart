@Tags(['golden'])
library;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:garda_lapangan/ui/core/themes/app_dimens.dart';
import 'package:garda_lapangan/ui/core/ui/floating_nav.dart';
import 'package:garda_lapangan/ui/core/ui/gl_bottom_sheet.dart';
import 'package:garda_lapangan/ui/core/ui/gl_button.dart';
import 'package:garda_lapangan/ui/core/ui/otp_field.dart';
import 'package:garda_lapangan/ui/core/ui/choices.dart';
import 'package:garda_lapangan/ui/gallery/widgets/gallery_screen.dart';

import '../../../../testing/app_tester.dart';
import 'components_test.dart' show keypad, navItems;

void main() {
  const sections = {
    'Merek': 'brand',
    'Tombol': 'buttons',
    'Pil': 'pills',
    'Isian': 'inputs',
    'Harga': 'price',
    'Lokasi dan foto': 'location_photo',
    'Kemajuan dan perjalanan': 'progress',
    'Keadaan': 'states',
  };

  Future<void> compare(WidgetTester tester, List<Widget> Function(BuildContext) children, String name) async {
    tester.usePhone(size: const Size(390, 3000));
    final area = GlobalKey();
    await tester.pumpThemed(
      SingleChildScrollView(
        child: RepaintBoundary(
          key: area,
          child: Builder(
            builder: (context) => ColoredBox(
              color: Theme.of(context).scaffoldBackgroundColor,
              child: Padding(
                padding: const EdgeInsets.all(AppDimens.screenPadding),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  spacing: AppDimens.space2,
                  children: children(context),
                ),
              ),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await expectLater(find.byKey(area), matchesGoldenFile('goldens/$name.png'));
  }

  testWidgets('every gallery section has a golden', (tester) async {
    late Iterable<String> titles;
    await tester.pumpThemed(
      Builder(
        builder: (context) {
          titles = gallerySections(context).keys;
          return const SizedBox();
        },
      ),
    );
    expect(titles, sections.keys);
  });

  for (final MapEntry(key: title, value: name) in sections.entries) {
    testWidgets(name, (tester) => compare(tester, (context) => gallerySections(context)[title]!, name));
  }

  testWidgets('keypad and nav', (tester) async {
    final code = TextEditingController(text: '204');
    addTearDown(code.dispose);
    await compare(
      tester,
      (_) => [
        keypad(),
        for (var index = 0; index < 4; index++)
          FloatingNav(items: navItems, selectedIndex: index, onSelected: (_) {}),
        for (var index = 0; index < 3; index++)
          GlSegmented(
            labels: const ['Semua', 'Di perangkat', 'Di server'],
            selectedIndex: index,
            onSelected: (_) {},
          ),
        OtpField(controller: code),
        OtpField(controller: code, hasError: true, boxHeight: 52),
      ],
      'keypad_nav',
    );
  });

  testWidgets('sheet', (tester) async {
    tester.usePhone();
    await tester.pumpThemed(
      Builder(
        builder: (context) => GlButton(
          label: 'Buka',
          onPressed: () => showGlBottomSheet<void>(
            context,
            label: 'Lembar',
            builder: (context) => GlBottomSheet(
              footer: [GlButton(label: 'Pakai foto ini', onPressed: () {})],
              children: [Text('Foto bukti', style: Theme.of(context).textTheme.titleLarge)],
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('Buka'));
    await tester.pumpAndSettle();
    await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/sheet.png'));
  });
}

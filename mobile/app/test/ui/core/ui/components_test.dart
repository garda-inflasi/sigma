import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:garda_lapangan/ui/core/themes/app_dimens.dart';
import 'package:garda_lapangan/ui/core/themes/app_motion.dart';
import 'package:garda_lapangan/ui/core/ui/floating_nav.dart';
import 'package:garda_lapangan/ui/core/ui/gl_bottom_sheet.dart';
import 'package:garda_lapangan/ui/core/ui/gl_button.dart';
import 'package:garda_lapangan/ui/core/ui/gl_toast.dart';
import 'package:garda_lapangan/ui/core/ui/otp_field.dart';
import 'package:garda_lapangan/ui/core/ui/pills.dart';
import 'package:garda_lapangan/ui/core/ui/price_card.dart';
import 'package:garda_lapangan/ui/core/ui/price_keypad.dart';
import 'package:garda_lapangan/ui/gallery/widgets/gallery_screen.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../../../../testing/app_tester.dart';

PriceKeypad keypad({bool isCompact = false, ValueChanged<String>? onKey, VoidCallback? onCollapse}) =>
    PriceKeypad(
      onKey: onKey ?? (_) {},
      onDelete: () {},
      onClear: () {},
      onCollapse: onCollapse ?? () {},
      saveLabel: 'Kirim harga',
      saveIcon: LucideIcons.send,
      onSave: () {},
      isCompact: isCompact,
    );

const navItems = [
  NavItem(icon: LucideIcons.clipboardCheck, label: 'Tugas'),
  NavItem(icon: LucideIcons.circlePlus, label: 'Input'),
  NavItem(icon: LucideIcons.history, label: 'Riwayat', badge: 120),
  NavItem(icon: LucideIcons.user, label: 'Profil'),
];

void main() {
  testWidgets('V3: everything tappable is at least 48 dp and has a label', (tester) async {
    tester.usePhone(size: const Size(390, 6000));
    final semantics = tester.ensureSemantics();
    await tester.pumpThemed(
      Builder(
        builder: (context) => SingleChildScrollView(
          child: Column(
            children: [
              for (final section in gallerySections(context).values) ...section,
              keypad(),
              FloatingNav(items: navItems, selectedIndex: 0, onSelected: (_) {}),
            ],
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final small = [
      for (final node in tester.semantics.simulatedAccessibilityTraversal())
        if (node.getSemanticsData() case final data
            when data.hasAction(SemanticsAction.tap) &&
                !data.flagsCollection.isTextField &&
                (node.rect.width < 47.9 || node.rect.height < 47.9))
          '${data.label} ${node.rect.size}',
    ];
    // On short screens the handle would reach over Lokasi and Foto; swiping down works there too.
    expect(small.where((entry) => !entry.startsWith('Ciutkan keypad')), isEmpty);
    await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
    semantics.dispose();
  });

  testWidgets('V2: less motion means zero durations and nothing that repeats', (tester) async {
    const still = AppMotion(isEnabled: false);
    for (final duration in [
      still.tab,
      still.push,
      still.rise,
      still.sheetEnter,
      still.sheetExit,
      still.press,
      still.popIn,
      still.toastEnter,
      still.toastExit,
      still.shake,
      still.knob,
      still.colorChange,
      still.progressBar,
      still.progressRing,
      still.stagger(5),
    ]) {
      expect(duration, Duration.zero);
    }
    await tester.pumpThemed(const SyncPill(state: SyncSending(2), onPressed: null));
    await tester.pump();
    expect(tester.hasRunningAnimations, isFalse);
    await tester.pumpThemed(const SyncPill(state: SyncSending(2), onPressed: null), hasMotion: true);
    await tester.pump(const Duration(seconds: 3));
    expect(tester.hasRunningAnimations, isTrue);
  });

  testWidgets('V6: nav, sheet and keypad stay 448 px wide in the middle of a wide screen', (tester) async {
    tester.usePhone(size: const Size(600, 900));
    await tester.pumpThemed(
      Builder(
        builder: (context) => Column(
          children: [
            keypad(),
            FloatingNav(items: navItems, selectedIndex: 0, onSelected: (_) {}),
            GlButton(
              label: 'Buka',
              onPressed: () => showGlBottomSheet<void>(
                context,
                label: 'Lembar',
                builder: (_) => const GlBottomSheet(children: [Text('Isi')]),
              ),
            ),
          ],
        ),
      ),
    );
    await tester.tap(find.text('Buka'));
    await tester.pumpAndSettle();
    for (final widget in [
      find.descendant(of: find.byType(PriceKeypad), matching: find.byType(Stack)).first,
      find.descendant(of: find.byType(FloatingNav), matching: find.byType(LayoutBuilder)),
      find.descendant(of: find.byType(GlBottomSheet), matching: find.byType(Material)),
    ]) {
      final area = tester.getRect(widget);
      expect(area.width, lessThanOrEqualTo(AppDimens.maxContentWidth));
      expect(area.width, greaterThan(430));
      expect(area.center.dx, moreOrLessEquals(300, epsilon: 1));
    }
  });

  testWidgets('the keypad has the height the layout counts on', (tester) async {
    for (final isCompact in [false, true]) {
      await tester.pumpThemed(Center(child: keypad(isCompact: isCompact)));
      final panel = find.descendant(of: find.byType(PriceKeypad), matching: find.byType(Container)).first;
      expect(tester.getSize(panel).height, PriceKeypad.panelHeight(isCompact: isCompact));
    }
  });

  testWidgets('keys report their digits and the whole cell counts', (tester) async {
    final keys = <String>[];
    var isCollapsed = false;
    await tester.pumpThemed(
      Center(
        child: keypad(onKey: keys.add, onCollapse: () => isCollapsed = true),
      ),
    );
    await tester.tap(find.text('7'));
    await tester.tap(find.text('000'));
    await tester.tapAt(tester.getCenter(find.text('1')) + const Offset(0, 25));
    await tester.tap(find.bySemanticsLabel('Ciutkan keypad'));
    expect(keys, ['7', '000', '1']);
    expect(isCollapsed, isTrue);
  });

  testWidgets('a sheet closes with system back, the scrim, and a drag on its handle', (tester) async {
    tester.usePhone();
    await tester.pumpThemed(
      Builder(
        builder: (context) => GlButton(
          label: 'Buka',
          onPressed: () => showGlBottomSheet<void>(
            context,
            label: 'Lembar',
            builder: (_) => GlBottomSheet(
              footer: [GlButton(label: 'Pakai', onPressed: () {})],
              children: [for (var index = 0; index < 60; index++) Text('Baris $index')],
            ),
          ),
        ),
      ),
    );
    for (final close in <Future<void> Function()>[
      () => tester.binding.handlePopRoute(),
      () => tester.tapAt(const Offset(195, 20)),
      () => tester.drag(find.byType(HandleBar), const Offset(0, 200)),
    ]) {
      await tester.tap(find.text('Buka'), warnIfMissed: false);
      await tester.pumpAndSettle();
      expect(tester.getSize(find.byType(GlBottomSheet)).height, moreOrLessEquals(844 * 0.9));
      expect(tester.getRect(find.text('Pakai')).bottom, lessThan(844));
      await close();
      await tester.pumpAndSettle();
      expect(find.byType(GlBottomSheet), findsNothing);
    }
  });

  testWidgets('a disabled button still answers, a busy one does not', (tester) async {
    var taps = 0;
    await tester.pumpThemed(GlButton(label: 'Verifikasi', isEnabled: false, onPressed: () => taps++));
    await tester.tap(find.text('Verifikasi'));
    await tester.pumpThemed(GlButton(label: 'Verifikasi', isBusy: true, onPressed: () => taps++));
    await tester.tap(find.byType(GlButton));
    expect(taps, 1);
  });

  testWidgets('a toast replaces the one before it and leaves by itself', (tester) async {
    await tester.pumpThemed(const SizedBox());
    final host = tester.state<ToastHostState>(find.byType(ToastHost))..show('Pertama');
    await tester.pump();
    host.show('Kedua');
    await tester.pump();
    expect(find.text('Pertama'), findsNothing);
    expect(find.text('Kedua'), findsOneWidget);
    await tester.pump(AppMotion.toastVisible);
    await tester.pumpAndSettle();
    expect(find.text('Kedua'), findsNothing);
  });

  testWidgets('a pasted code keeps six digits', (tester) async {
    final code = TextEditingController();
    addTearDown(code.dispose);
    await tester.pumpThemed(OtpField(controller: code));
    await tester.enterText(find.byType(TextField), '204 118-99');
    expect(code.text, '204118');
  });

  testWidgets('the badge stops at 99+', (tester) async {
    await tester.pumpThemed(FloatingNav(items: navItems, selectedIndex: 0, onSelected: (_) {}));
    expect(find.text('99+'), findsOneWidget);
  });

  testWidgets('the price card survives large text', (tester) async {
    tester.usePhone(size: const Size(360, 740));
    await tester.pumpThemed(
      Builder(
        builder: (context) => ListView(
          children: [for (final widget in gallerySections(context)['Harga']!.whereType<PriceCard>()) widget],
        ),
      ),
      textScale: 1.3,
    );
    expect(tester.takeException(), isNull);
  });
}

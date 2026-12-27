import 'package:clock/clock.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:garda_lapangan/domain/models/network_state.dart';
import 'package:garda_lapangan/domain/models/price_entry.dart';
import 'package:garda_lapangan/routing/routes.dart';
import 'package:garda_lapangan/ui/conflict/widgets/price_position_line.dart';

import '../../../testing/fakes/app_fakes.dart';
import '../../../testing/finders.dart';
import '../../../testing/models/sample_data.dart';

void main() {
  late AppFakes fakes;
  setUp(() => fakes = AppFakes()..sync.isServerReachable = false);

  void testAtNine(String description, Future<void> Function(WidgetTester tester) body) =>
      testWidgets(description, (tester) => withClock(Clock.fixed(SampleData.now), () => body(tester)));

  Future<void> open(WidgetTester tester) => fakes.pumpApp(tester, location: Routes.conflicts);

  test('the line runs from 92% of the lowest to 106% of the highest price', () {
    const prices = [42000, 38000, 39500];
    expect(PricePositionLine.position(38000, prices), closeTo((38000 - 34960) / (44520 - 34960), 0.0001));
    expect(PricePositionLine.position(42000, prices), lessThan(1));
    expect(PricePositionLine.position(100, const [100, 100]), closeTo(0.57, 0.01));
  });

  testAtNine('both prices, times and the difference, without a name', (tester) async {
    fakes.sync.hold([SampleData.conflict()]);
    await open(tester);
    for (final text in [
      'Bawang Merah · Pasar Peunayong',
      'Rp 42.000',
      'Rp 38.000',
      '09.12 · di area pasar',
      '08.05 · petugas lain',
      '+Rp 4.000 · +10,5%',
      'Rp 39.500',
    ]) {
      expect(find.text(text), findsOneWidget, reason: text);
    }
    expect(find.bySemanticsLabel('Harga saya Rp 4.000 di atas pembanding, median Rp 39.500'), findsOneWidget);
  });

  testAtNine('without a median its row, marker and legend are gone', (tester) async {
    fakes.sync.hold([
      SampleData.entry(
        'MYK-CRH',
        17000,
        state: EntryState.conflict,
        conflict: PriceConflict(otherPrice: 17500, otherRecordedAt: SampleData.today(8, 5)),
      ),
    ]);
    await open(tester);
    expect(find.text('−Rp 500 · -2,9%'), findsOneWidget);
    expect(find.textContaining('Median'), findsNothing);
  });

  testAtNine('C4, KD14: a note is needed, works offline, and is limited', (tester) async {
    fakes.sync
      ..network = NetworkState.offline
      ..hold([SampleData.conflict()]);
    await open(tester);
    expect(tester.isEnabled('Kirim dengan catatan'), isFalse);
    await tester.enterText(find.byType(TextField), '   ');
    await tester.pump();
    expect(tester.isEnabled('Kirim dengan catatan'), isFalse);
    await tester.enterText(find.byType(TextField), 'x' * 399);
    await tester.pump();
    expect(find.textContaining('/500'), findsNothing);
    await tester.enterText(find.byType(TextField), 'x' * 600);
    await tester.pump();
    expect(find.text('500/500'), findsOneWidget);
    await tester.enterText(find.byType(TextField), ' Pedagang baru turun barang ');
    await tester.pump();
    await tester.tap(button('Kirim dengan catatan'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    expect(fakes.conflicts.notes.single.$2, 'Pedagang baru turun barang');
    expect(find.text('Dikirim dengan catatan untuk validator'), findsOneWidget);
    await tester.finish();
    expect(find.text('Tidak ada konflik harga. Semua aman.'), findsOneWidget);
  });

  testAtNine('the oldest conflict comes first, then the next with an empty note', (tester) async {
    fakes.sync.hold([
      SampleData.conflict(),
      SampleData.entry(
        'GLS-PSR',
        19000,
        state: EntryState.conflict,
        recordedAt: SampleData.today(9, 20),
        conflict: const PriceConflict(otherPrice: 18000),
      ),
    ]);
    await open(tester);
    expect(find.text('Bawang Merah · Pasar Peunayong'), findsOneWidget);
    await tester.enterText(find.byType(TextField), 'Benar');
    await tester.pump();
    await tester.tapAndSettle(button('Kirim dengan catatan'));
    await tester.finish();
    expect(find.text('Gula Pasir · Pasar Peunayong'), findsOneWidget);
    expect(tester.widget<TextField>(find.byType(TextField)).controller!.text, isEmpty);
  });

  testAtNine('changing the price goes through Input and replaces the same entry', (tester) async {
    fakes.sync.hold([SampleData.conflict()]);
    await open(tester);
    await tester.tapAndSettle(button('Ubah harga saya'));
    expect(find.text('Bawang Merah'), findsOneWidget);
    await tester.typePrice('39000');
    await tester.tapAndSettle(button('Kirim harga'));
    expect(fakes.prices.saved.single.replaces, SampleData.conflict().localId);
    await tester.finish();
  });

  testAtNine('a conflict that leaves room only for another price has no note', (tester) async {
    fakes.sync.hold([
      SampleData.entry(
        'BWM-LKL',
        42000,
        state: EntryState.conflict,
        conflict: const PriceConflict(otherPrice: 38000, acceptsNote: false),
      ),
    ]);
    await open(tester);
    expect(find.byType(TextField), findsNothing);
    expect(button('Kirim dengan catatan'), findsNothing);
    expect(button('Ubah harga saya'), findsOneWidget);
  });
}

import 'dart:async';

import 'package:clock/clock.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:garda_lapangan/domain/models/app_failure.dart';
import 'package:garda_lapangan/domain/models/history.dart';
import 'package:garda_lapangan/domain/models/network_state.dart';
import 'package:garda_lapangan/domain/models/price_entry.dart';
import 'package:garda_lapangan/routing/routes.dart';
import 'package:garda_lapangan/ui/conflict/widgets/conflict_screen.dart';
import 'package:garda_lapangan/ui/history/widgets/entry_detail_sheet.dart';
import 'package:garda_lapangan/ui/history/widgets/history_labels.dart';
import 'package:garda_lapangan/ui/price_entry/widgets/price_entry_screen.dart';

import '../../../testing/fakes/app_fakes.dart';
import '../../../testing/finders.dart';
import '../../../testing/models/sample_data.dart';

void main() {
  late AppFakes fakes;
  setUp(() => fakes = AppFakes()..sync.isServerReachable = false);

  void testAtNine(String description, Future<void> Function(WidgetTester tester) body) =>
      testWidgets(description, (tester) => withClock(Clock.fixed(SampleData.now), () => body(tester)));

  Future<void> open(WidgetTester tester, {Object? extra}) =>
      fakes.pumpApp(tester, location: Routes.history, extra: extra);

  Finder segment(String text) => find.textContaining(text, findRichText: true);

  List<HistoryEntry> older(int count) => [
    for (var index = 0; index < count; index++)
      SampleData.historyEntry(
        'GLS-PSR',
        18000 + index,
        localId: 'older-$index',
        serverId: '${1000 - index}',
        serverStatus: ServerStatus.published,
        recordedAt: SampleData.yesterday(8, 0).subtract(Duration(hours: index)),
      ),
  ];

  testAtNine('groups by day and counts what is here and what is there', (tester) async {
    await open(tester);
    expect(find.text('HARI INI · 5 ENTRI'), findsOneWidget);
    for (final text in ['Semua 7', 'Di perangkat 3', 'Di server 4']) {
      expect(segment(text), findsOneWidget, reason: text);
    }
    await tester.tapAndSettle(segment('Di perangkat 3'));
    expect(find.text('Minyak Goreng Curah'), findsOneWidget);
    expect(find.text('Bawang Merah'), findsNothing);
    await tester.tapAndSettle(segment('Di server 4'));
    expect(find.text('Minyak Goreng Curah'), findsNothing);
    expect(find.text('KEMARIN · 2 ENTRI'), findsOneWidget);
  });

  testAtNine('R1, L15: a price that arrives changes its row and stays one row', (tester) async {
    await open(tester);
    expect(find.text('Di perangkat'), findsNWidgets(2));
    fakes.history.entries = [
      SampleData.historyEntry(
        'MYK-CRH',
        17500,
        serverId: '42',
        serverStatus: ServerStatus.submitted,
        recordedAt: SampleData.today(9, 20),
      ),
      ...fakes.history.entries.skip(1),
    ];
    // Only the queue says something; nobody pulls the list.
    fakes.sync.hold([]);
    await tester.pumpAndSettle();
    expect(find.text('Minyak Goreng Curah'), findsOneWidget);
    expect(find.text('Di perangkat'), findsOneWidget);
    expect(segment('Di perangkat 2'), findsOneWidget);
  });

  testAtNine('R2: scrolling loads the next page once, with a plus until the end', (tester) async {
    fakes.history
      ..entries = [...SampleData.history(), ...older(20)]
      ..pages.add([
        SampleData.historyEntry(
          'DAG-RAS',
          35000,
          localId: 'last',
          serverId: '1',
          serverStatus: ServerStatus.published,
          recordedAt: SampleData.yesterday(8, 0).subtract(const Duration(days: 3)),
        ),
      ])
      ..isLoading = Completer();
    await open(tester);
    expect(segment('Semua 27+'), findsOneWidget);
    await tester.fling(find.byType(CustomScrollView), const Offset(0, -3000), 5000);
    await tester.pump(const Duration(seconds: 2));
    await tester.drag(find.byType(CustomScrollView), const Offset(0, -200));
    await tester.pump();
    expect(fakes.history.moreLoads, 1);
    // A price recorded meanwhile goes on top and pushes nothing away.
    fakes.history.entries = [
      SampleData.historyEntry('BRS-MED', 13600, localId: 'new', isUnsent: true),
      ...fakes.history.entries,
    ];
    fakes.history.isLoading!.complete();
    await tester.pumpAndSettle();
    expect(fakes.history.moreLoads, 1);
    await tester.drag(find.byType(CustomScrollView), const Offset(0, 6000));
    await tester.pumpAndSettle();
    expect(segment('Semua 29'), findsOneWidget);
    expect(segment('Semua 29+'), findsNothing);
  });

  testAtNine('a page that does not come can be asked for again', (tester) async {
    fakes.history
      ..entries = SampleData.history().take(2).toList()
      ..pages.add(older(1));
    await open(tester);
    fakes.history.failure = const AppFailure('x', isOffline: true);
    await tester.drag(find.byType(CustomScrollView), const Offset(0, -50));
    await tester.pumpAndSettle();
    expect(find.text('Belum ada sinyal · muat lagi'), findsOneWidget);
    fakes.history.failure = null;
    await tester.tapAndSettle(find.text('Belum ada sinyal · muat lagi'));
    expect(segment('Semua 3'), findsOneWidget);
  });

  testAtNine('offline shows the time of the data, an empty list says so', (tester) async {
    fakes.sync.network = NetworkState.offline;
    fakes.history
      ..entries = []
      ..failure = const AppFailure('x', isOffline: true);
    await open(tester);
    expect(find.text('Data server per 21 Des 2026, 08.10'), findsOneWidget);
    expect(find.text('Belum ada entri di sini.'), findsOneWidget);
  });

  testAtNine('without anything kept, a refusal of the server can be tried again', (tester) async {
    fakes.history
      ..entries = []
      ..serverTime = null
      ..failure = const AppFailure('Server sedang sibuk.', requestId: 'req-1');
    await open(tester);
    expect(find.text('Server sedang sibuk.'), findsOneWidget);
    fakes.history
      ..failure = null
      ..entries = SampleData.history();
    await tester.tapAndSettle(button('Coba lagi'));
    expect(find.text('Bawang Merah'), findsOneWidget);
  });

  testAtNine('the red card opens the price to compare', (tester) async {
    fakes.sync.hold([SampleData.conflict()]);
    await open(tester);
    expect(find.text('1 harga perlu dicek'), findsOneWidget);
    await tester.tapAndSettle(find.text('1 harga perlu dicek'));
    expect(find.byType(ConflictScreen), findsOneWidget);
  });

  testAtNine('a notification about a refusal shows only refused prices, until the chip is gone', (
    tester,
  ) async {
    await open(tester, extra: OpenRejectedRequest());
    expect(find.text('Bawang Putih'), findsOneWidget);
    expect(find.text('Cabai Merah Keriting'), findsNothing);
    await tester.tapAndSettle(find.text('Ditolak  ✕'));
    expect(find.text('Cabai Merah Keriting'), findsOneWidget);
  });

  group('Detail kiriman', () {
    testAtNine('R4: recording again fills Input with the old price as a new entry', (tester) async {
      await open(tester);
      await tester.reachAndTap(find.text('Bawang Putih'));
      expect(find.textContaining('Alasan penolakan: Harga tidak cocok', findRichText: true), findsOneWidget);
      await tester.tapAndSettle(button('Catat ulang'));
      expect(find.byType(PriceEntryScreen), findsOneWidget);
      expect(typedPrice('52.000'), findsOneWidget);
      await tester.tapAndSettle(button('Kirim harga'));
      expect(fakes.prices.saved.single.replaces, isNull);
      expect(fakes.prices.saved.single.commodityId, 'BWP-HON');
      expect(fakes.prices.saved.single.taskId, 'pny');
      expect(fakes.history.entries.last.localId, 'old-bawang');
      await tester.finish();
      await tester.close();
    });

    testAtNine('a photo that failed is sent now, only with a signal', (tester) async {
      fakes.sync.network = NetworkState.offline;
      await open(tester);
      await tester.reachAndTap(find.text('Telur Ayam Ras'));
      expect(find.text('Gagal karena sinyal, bisa diulang'), findsOneWidget);
      await tester.tap(button('Ulangi upload foto'));
      await tester.pump();
      expect(fakes.sync.sentPhotos, isEmpty);
      expect(find.text('Butuh sinyal untuk mengunggah foto'), findsOneWidget);
      await tester.finish();
      fakes.sync.network = NetworkState.wifi;
      await tester.finish();
      fakes.history.entries = [
        for (final entry in fakes.history.entries)
          entry.commodityId == 'TLR-RAS'
              ? SampleData.historyEntry(
                  'TLR-RAS',
                  29000,
                  serverId: '40',
                  serverStatus: ServerStatus.submitted,
                )
              : entry,
      ];
      await tester.tap(button('Ulangi upload foto'));
      await tester.pump();
      await tester.pump();
      expect(fakes.sync.sentPhotos, ['a3f1-TLR-RAS-9c']);
      expect(find.text('Foto berhasil diunggah'), findsOneWidget);
      await tester.finish();
      expect(button('Ulangi upload foto'), findsNothing);
    });

    testAtNine('KD21: a conflict that is only on the server is brought here to compare', (tester) async {
      await open(tester);
      await tester.reachAndTap(find.text('Bawang Merah'));
      expect(find.text('Perlu dicek (409)'), findsOneWidget);
      await tester.tapAndSettle(button('Bandingkan harga'));
      expect(fakes.prices.openedServerEntries, ['41']);
      expect(find.byType(EntryDetailSheet), findsNothing);
      expect(find.byType(ConflictScreen), findsOneWidget);
    });

    testAtNine('R3: an entry of somebody else says it is not there', (tester) async {
      await open(tester);
      final context = tester.element(find.text('Riwayat').first);
      unawaited(showEntryDetailSheet(context, (localId: null, serverId: '999')));
      await tester.pumpAndSettle();
      expect(find.text('Data tidak ditemukan atau sudah dihapus.'), findsOneWidget);
    });

    test('the timeline names every step the way the entry went', () {
      List<String> titles(HistoryEntry entry, {List<PriceChange> changes = const []}) => withClock(
        Clock.fixed(SampleData.now),
        () => [
          for (final step in timelineOf(EntryDetail(entry: entry, priceChanges: changes), isOnline: false))
            step.title,
        ],
      );
      final entries = SampleData.history();
      expect(titles(entries.first), ['Disimpan di HP', 'Terkirim ke server', 'Foto terunggah', 'Validasi']);
      expect(titles(entries.last, changes: [PriceChange(52000, SampleData.now)]), [
        'Disimpan di HP',
        'Terkirim ke server',
        'Harga diubah menjadi Rp 52.000',
        'Foto terunggah',
        'Ditolak validator',
      ]);
      expect(titles(entries[5]).last, 'Divalidasi & dipublikasi');
      expect(
        titles(SampleData.historyEntry('BWM-LKL', 1000, state: EntryState.rejected))[1],
        'Tidak diterima server',
      );
    });
  });
}

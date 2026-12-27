import 'package:clock/clock.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:garda_lapangan/domain/models/app_failure.dart';
import 'package:garda_lapangan/domain/models/network_state.dart';
import 'package:garda_lapangan/domain/models/officer_profile.dart';
import 'package:garda_lapangan/domain/models/sync_overview.dart';
import 'package:garda_lapangan/domain/models/task.dart';
import 'package:garda_lapangan/routing/routes.dart';
import 'package:garda_lapangan/ui/core/ui/task_card.dart';
import 'package:garda_lapangan/ui/price_entry/widgets/price_entry_screen.dart';
import 'package:garda_lapangan/ui/tasks/widgets/task_detail_sheet.dart';

import '../../../testing/fakes/app_fakes.dart';
import '../../../testing/finders.dart';
import '../../../testing/models/sample_data.dart';

void main() {
  late AppFakes fakes;
  setUp(() => fakes = AppFakes());

  void testAtNine(String description, Future<void> Function(WidgetTester tester) body) =>
      testWidgets(description, (tester) => withClock(Clock.fixed(SampleData.now), () => body(tester)));

  Future<void> open(WidgetTester tester) => fakes.pumpApp(tester, location: Routes.tasks);

  testAtNine('the day at a glance, late tasks first', (tester) async {
    await open(tester);
    expect(find.text('Halo, Aulia'), findsOneWidget);
    expect(find.text('Kota Banda Aceh'), findsOneWidget);
    expect(find.text('Target hari ini · Sen, 21 Des'), findsOneWidget);
    expect(find.textContaining('7 / 23 komoditas', findRichText: true), findsOneWidget);
    expect(find.text('4 tugas aktif · terdekat 11.00'), findsOneWidget);
    final first = tester.widget<TaskCard>(find.byType(TaskCard).first);
    expect((first.marketName, first.dueLabel), ('Pasar Lambaro', 'Lewat tenggat 09.00'));
    expect(find.text('Tenggat 11.00'), findsOneWidget);
  });

  testAtNine('a due time on another day shows the day', (tester) async {
    fakes.tasks.tasks = [
      FieldTask(
        id: 'x',
        marketId: 'BNA-LMN',
        marketName: 'Pasar Al-Mahirah',
        status: TaskStatus.notStarted,
        completedCount: 0,
        target: 4,
        dueAt: DateTime.utc(2026, 12, 22, 7),
      ),
    ];
    await open(tester);
    expect(find.text('Tenggat Sel, 22 Des 14.00'), findsOneWidget);
  });

  testAtNine('chips filter, and an empty filter says so', (tester) async {
    await open(tester);
    await tester.tapAndSettle(find.text('Berjalan').first);
    expect(find.byType(TaskCard), findsOneWidget);
    await tester.drag(find.text('Belum').first, const Offset(-300, 0));
    await tester.pumpAndSettle();
    await tester.tapAndSettle(find.text('Selesai'));
    expect(find.text('Tidak ada tugas dengan status ini.'), findsOneWidget);
  });

  testAtNine('what was finished on another day is not part of the target', (tester) async {
    FieldTask task(String id, TaskStatus status, int done, DateTime dueAt) => FieldTask(
      id: id,
      marketId: 'BNA-LMN',
      marketName: 'Pasar Al-Mahirah',
      status: status,
      completedCount: done,
      target: 4,
      dueAt: dueAt,
    );
    fakes.tasks.tasks = [
      task('a', TaskStatus.overdue, 1, DateTime.utc(2026, 12, 20, 7)),
      task('b', TaskStatus.completed, 4, DateTime.utc(2026, 12, 21, 1)),
      task('c', TaskStatus.completed, 4, DateTime.utc(2026, 12, 18, 7)),
    ];
    await open(tester);
    expect(find.textContaining('5 / 8 komoditas', findRichText: true), findsOneWidget);
    expect(find.text('1 tugas aktif · semua lewat tenggat'), findsOneWidget);
    expect(find.byType(TaskCard, skipOffstage: false), findsNWidgets(3));
  });

  testAtNine('T5: without a task the summary and the filters stay, and a price can be recorded', (
    tester,
  ) async {
    fakes.tasks.tasks = [];
    await open(tester);
    expect(find.textContaining('0 / 0 komoditas', findRichText: true), findsOneWidget);
    expect(find.text('Belum ada tugas'), findsOneWidget);
    await tester.tapAndSettle(find.text('Berjalan'));
    expect(find.text('Tidak ada tugas dengan status ini.'), findsOneWidget);
    await tester.tapAndSettle(find.text('Semua'));
    expect(find.text('Belum ada tugas dari koordinator.'), findsOneWidget);
    await tester.tapAndSettle(button('Catat harga'));
    expect(find.byType(PriceEntryScreen), findsOneWidget);
  });

  testAtNine('an account that records nothing is not sent to Input', (tester) async {
    fakes.tasks.tasks = [];
    fakes.profile.current = const OfficerProfile(
      name: 'Rina',
      regencyName: 'KOTA BANDA ACEH',
      mayRecord: false,
    );
    await open(tester);
    expect(find.text('Kota Banda Aceh'), findsOneWidget);
    expect(find.text('Akun ini tidak mencatat harga.'), findsOneWidget);
    expect(button('Catat harga'), findsNothing);
  });

  testAtNine('pulling down reloads, and keeps the list without a signal', (tester) async {
    await open(tester);
    final loads = fakes.tasks.loads;
    fakes.tasks.failure = const AppFailure('x', isOffline: true);
    await tester.fling(find.text('Tugas dari koordinator'), const Offset(0, 400), 1000);
    await tester.pump(const Duration(seconds: 1));
    await tester.pump(const Duration(milliseconds: 300));
    expect(fakes.tasks.loads, loads + 1);
    expect(find.text('Belum ada sinyal. Data terakhir ditampilkan.'), findsOneWidget);
    expect(find.byType(TaskCard), findsWidgets);
    await tester.finish();
  });

  testAtNine('T3: a finished round shows what the server made of the task', (tester) async {
    await open(tester);
    expect(find.text('Tuntas'), findsNothing);
    fakes.tasks.tasks = [SampleData.task('pny', 0, 8, 8, TaskStatus.completed, 11, 0)];
    final loads = fakes.tasks.loads;
    fakes.sync.queue = SyncOverview(lastSyncedAt: SampleData.now);
    await tester.pumpAndSettle();
    expect(fakes.tasks.loads, loads + 1);
    expect(find.text('Tuntas'), findsOneWidget);
  });

  testAtNine('L15: pill, badge and banner show the same number', (tester) async {
    fakes.sync
      ..network = NetworkState.offline
      ..hold(SampleData.queue());
    await open(tester);
    expect(find.text('Offline · 3'), findsOneWidget);
    expect(find.textContaining('3 entri tersimpan aman di HP'), findsOneWidget);
    expect(find.text('3'), findsOneWidget, reason: 'badge of Riwayat');
  });

  testAtNine('the checklist has the unfilled ones on top and the button in view', (tester) async {
    fakes.sync.hold([...SampleData.queue(), SampleData.conflict()]);
    fakes.sync.isServerReachable = false;
    await open(tester);
    await tester.tapAndSettle(find.text('Pasar Peunayong'));
    expect(find.text('3 belum diisi'), findsOneWidget);
    expect(find.text('Radius 350 m'), findsOneWidget);
    expect(find.text('Belum diisi · per kg'), findsNWidgets(3));
    expect(button('Isi berikutnya: Cabai Merah Keriting').hitTestable(), findsOneWidget);
    expect(find.text('Terkirim · foto belum terunggah'), findsOneWidget);
    double top(String name) =>
        tester.getTopLeft(find.descendant(of: find.byType(TaskDetailSheet), matching: find.text(name))).dy;
    expect(top('Gula Pasir'), lessThan(top('Beras Medium')));
    await tester.ensureVisible(find.text('Rp 42.000'));
    await tester.pumpAndSettle();
    await tester.tapAndSettle(find.text('Rp 42.000'));
    expect(find.text('HTTP 409'), findsOneWidget);
  });

  testAtNine('a refused price has to be recorded again', (tester) async {
    fakes.tasks.items['pny'] = const [
      TaskItem(commodityId: 'BRS-MED', name: 'Beras Medium', unit: 'kg', state: TaskItemState.rejected),
      TaskItem(commodityId: 'GLS-PSR', name: 'Gula Pasir', unit: 'kg', state: TaskItemState.onPhone),
    ];
    await open(tester);
    await tester.tapAndSettle(find.text('Pasar Peunayong'));
    expect(find.text('Ditolak · catat ulang'), findsOneWidget);
    expect(find.text('Terisi'), findsOneWidget, reason: 'the price itself is not known');
    await tester.tapAndSettle(button('Catat ulang'));
    expect(find.byType(PriceEntryScreen), findsOneWidget);
    expect(find.text('Beras Medium'), findsOneWidget);
  });

  testAtNine('T6: commodity after commodity without touching the list, then the task is done', (
    tester,
  ) async {
    fakes.sync.network = NetworkState.offline;
    await open(tester);
    await tester.tapAndSettle(find.text('Pasar Peunayong'));
    for (final (name, price) in [
      ('Cabai Merah Keriting', '62000'),
      ('Bawang Putih', '38000'),
      ('Gula Pasir', '18000'),
    ]) {
      await tester.tapAndSettle(button('Isi berikutnya: $name'));
      expect(find.byType(PriceEntryScreen), findsOneWidget);
      expect(find.text(name), findsOneWidget);
      await tester.typePrice(price);
      await tester.tap(button('Simpan ke perangkat'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));
      expect(find.byType(TaskDetailSheet), findsNothing);
      await tester.pump(const Duration(milliseconds: 100));
      await tester.pumpAndSettle();
      expect(find.byType(TaskDetailSheet), findsOneWidget);
      await tester.finish();
    }
    expect(fakes.prices.saved.map((price) => price.taskId), everyElement('pny'));
    expect(find.text('Semua terisi'), findsOneWidget);
    await tester.tap(button('Tandai tugas selesai'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.text('Pasar Peunayong ditandai selesai'), findsOneWidget);
    expect(fakes.tasks.completed, ['pny']);
    await tester.finish();
  });

  testAtNine('whoever goes to another tab is not pulled back into the sheet', (tester) async {
    await fakes.pumpApp(tester, location: Routes.priceEntry);
    await tester.typePrice('63000');
    await tester.tap(button('Kirim harga'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 50));
    await tester.tap(find.text('Profil'));
    await tester.pump();
    await tester.finish();
    expect(find.byType(TaskDetailSheet), findsNothing);
  });
}

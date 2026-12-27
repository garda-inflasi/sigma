import 'package:flutter_test/flutter_test.dart';
import 'package:garda_lapangan/domain/models/app_failure.dart';
import 'package:garda_lapangan/domain/models/session_state.dart';
import 'package:garda_lapangan/routing/routes.dart';
import 'package:garda_lapangan/ui/core/ui/floating_nav.dart';
import 'package:garda_lapangan/ui/startup/widgets/initial_sync_screen.dart';
import 'package:garda_lapangan/ui/tasks/widgets/tasks_screen.dart';

import '../../../testing/fakes/app_fakes.dart';
import '../../../testing/finders.dart';

void main() {
  late AppFakes fakes;
  setUp(() => fakes = AppFakes());

  const needsAcceptance = AppFailure(
    'Setujui kode etik dulu.',
    code: 'KODE_ETIK_BELUM',
    action: OpenScreen('kode-etik'),
  );

  testWidgets('the first download explains itself, and continues where it stopped', (tester) async {
    fakes.referenceData
      ..stored = null
      ..failure = const AppFailure('Tidak ada sinyal.', isOffline: true);
    fakes.auth.session = const SignedIn('a');
    await fakes.pumpApp(tester);
    expect(find.byType(InitialSyncScreen), findsOneWidget);
    expect(find.text('Mengunduh pasar, komoditas, dan tugas…'), findsOneWidget);
    expect(find.textContaining('Unduhan pertama butuh jaringan.'), findsOneWidget);
    expect(find.byType(FloatingNav), findsNothing);
    final taskLoads = fakes.tasks.loads;
    fakes.referenceData.failure = null;
    await tester.tapAndSettle(find.text('Coba lagi'));
    expect(find.byType(FloatingNav), findsOneWidget);
    // Once more by Tugas itself, not by the download.
    expect(fakes.tasks.loads, lessThanOrEqualTo(taskLoads + 1));
  });

  testWidgets('a role without reference data still reaches the start', (tester) async {
    fakes.referenceData
      ..stored = null
      ..failure = const AppFailure('Tidak berizin.', code: 'TIDAK_BERIZIN');
    fakes.auth.session = const SignedIn('a');
    await fakes.pumpApp(tester);
    expect(find.byType(TasksScreen), findsOneWidget);
  });

  testWidgets('with a cache the app opens without waiting, and refreshes behind it', (tester) async {
    fakes.referenceData.failure = const AppFailure('Tidak ada sinyal.', isOffline: true);
    await fakes.pumpApp(tester, location: Routes.tasks);
    expect(find.byType(FloatingNav), findsOneWidget);
    expect(fakes.referenceData.loads, 1);
  });

  testWidgets('the screen asks for the box first, then shows when it was accepted', (tester) async {
    await fakes.pumpApp(tester, location: Routes.codeOfConduct);
    expect(find.text('v1.0'), findsOneWidget);
    expect(find.text('Hadir di area pasar yang ditugaskan'), findsOneWidget);
    expect(tester.isEnabled('Setuju'), isFalse);
    await tester.tap(button('Setuju'));
    await tester.pump();
    expect(find.text('Centang pernyataan persetujuan dulu'), findsOneWidget);
    expect(fakes.codeOfConduct.accepted, isEmpty);
    await tester.tapAndSettle(find.text('Saya telah membaca dan menyetujui kode etik ini'));
    await tester.tapAndSettle(button('Setuju'));
    expect(fakes.codeOfConduct.accepted, ['v1.0']);
    expect(find.text('Kode etik v1.0 disetujui'), findsOneWidget);
    expect(find.text('Disetujui pada 21 Des 2026, 08.10'), findsOneWidget);
    expect(tester.isEnabled('Sudah disetujui'), isFalse);
    await tester.finish();
  });

  testWidgets('saving waits for the acceptance and then goes on by itself', (tester) async {
    fakes.prices.failure = needsAcceptance;
    await fakes.pumpApp(tester, location: Routes.priceEntry);
    await tester.typePrice('63000');
    await tester.tapAndSettle(button('Kirim harga'));
    expect(find.text('Setujui kode etik dulu'), findsOneWidget);
    expect(find.text('Sekali per versi (v1.0), sebelum kiriman harga pertama.'), findsOneWidget);

    // Closing it keeps what was typed.
    await tester.tapAt(const Offset(195, 20));
    await tester.pumpAndSettle();
    expect(find.text('Setujui kode etik dulu'), findsNothing);
    expect(typedPrice('63.000'), findsOneWidget);

    await tester.tapAndSettle(button('Kirim harga'));
    await tester.tapAndSettle(find.text('Saya telah membaca dan menyetujui'));
    fakes.prices.failure = null;
    await tester.tapAndSettle(button('Setuju & simpan harga'));
    expect(fakes.codeOfConduct.accepted, ['v1.0']);
    expect(fakes.prices.saved.single.price, 63000);
    await tester.finish();
  });
}

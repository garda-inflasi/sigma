import 'package:clock/clock.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:garda_lapangan/domain/models/app_failure.dart';
import 'package:garda_lapangan/domain/models/network_state.dart';
import 'package:garda_lapangan/domain/models/officer_profile.dart';
import 'package:garda_lapangan/domain/models/performance.dart';
import 'package:garda_lapangan/routing/routes.dart';
import 'package:garda_lapangan/ui/auth/widgets/sign_in_screen.dart';
import 'package:garda_lapangan/ui/core/ui/progress.dart';
import 'package:garda_lapangan/ui/profile/widgets/edit_profile_screen.dart';

import '../../../testing/fakes/app_fakes.dart';
import '../../../testing/finders.dart';
import '../../../testing/models/sample_data.dart';

void main() {
  late AppFakes fakes;
  setUp(() => fakes = AppFakes()..sync.isServerReachable = false);

  void testAtNine(String description, Future<void> Function(WidgetTester tester) body) =>
      testWidgets(description, (tester) => withClock(Clock.fixed(SampleData.now), () => body(tester)));

  Future<void> open(WidgetTester tester) => fakes.pumpApp(tester, location: Routes.profile);

  testAtNine('who, how the month goes, and what is on', (tester) async {
    fakes.sync.hold(SampleData.queue());
    await open(tester);
    for (final text in [
      'Aulia Rahman',
      'Petugas pasar · Kota Banda Aceh',
      '+62 812 6677 4410',
      'Desember 2026',
      '128',
      '92%',
      '88%',
      '97%',
      '3 aktif',
      '3 antre',
    ]) {
      expect(find.text(text), findsOneWidget, reason: text);
    }
    // "Entri terkirim" has no goal to measure against.
    expect(find.byType(ProgressBar), findsNWidgets(3));
  });

  testAtNine('R5: a month without data is not zero percent', (tester) async {
    fakes.performance.stored = Performance(month: '2026-12', sentEntries: 0, updatedAt: SampleData.now);
    await open(tester);
    expect(find.text('Belum ada data'), findsNWidgets(3));
    expect(find.text('0%'), findsNothing);
    expect(find.byType(ProgressBar), findsNothing);
  });

  testAtNine('offline the numbers carry their time and the device count is gone', (tester) async {
    fakes.sync.network = NetworkState.offline;
    fakes.performance.failure = const AppFailure('x', isOffline: true);
    fakes.devices.failure = const AppFailure('x', isOffline: true);
    await open(tester);
    expect(find.text('Data per 21 Des 2026, 08.10'), findsOneWidget);
    expect(find.text('3 aktif'), findsNothing);
  });

  testAtNine('an account that records nothing has no performance', (tester) async {
    fakes.profile.current = const OfficerProfile(name: 'Rina', role: 'Koordinator', mayRecord: false);
    await open(tester);
    expect(find.text('Kinerja bulan ini'), findsNothing);
    expect(find.text('Kode etik pencacah'), findsNothing);
  });

  testAtNine('editing checks name and number first, then shows them everywhere', (tester) async {
    await open(tester);
    await tester.tapAndSettle(find.bySemanticsLabel('Edit profil'));
    await tester.enterText(find.byType(TextField).at(0), 'Au');
    await tester.enterText(find.byType(TextField).at(1), '812');
    await tester.pumpAndSettle();
    expect(find.text('Nama 3 sampai 100 karakter'), findsOneWidget);
    expect(find.text('Nomor terlihat belum lengkap'), findsOneWidget);
    await tester.tapAndSettle(button('Simpan perubahan'));
    expect(fakes.profile.updates, isEmpty);
    await tester.enterText(find.byType(TextField).at(0), 'Aulia Putri');
    await tester.enterText(find.byType(TextField).at(1), '812 6677 4411');
    await tester.pumpAndSettle();
    fakes.profile.failure = const AppFailure('x', isOffline: true);
    await tester.tapAndSettle(button('Simpan perubahan'));
    expect(find.text('Butuh sinyal untuk menyimpan profil.'), findsOneWidget);
    fakes.profile.failure = null;
    await tester.tapAndSettle(button('Simpan perubahan'));
    expect(fakes.profile.updates, [('Aulia Putri', '812 6677 4411')]);
    expect(find.byType(EditProfileScreen), findsNothing);
    expect(find.text('Aulia Putri'), findsOneWidget);
    await tester.finish();
  });

  testAtNine('K4: erasing warns about unsent prices, works offline, and signs out', (tester) async {
    fakes.sync
      ..network = NetworkState.offline
      ..hold(SampleData.queue());
    await open(tester);
    await tester.reachAndTap(find.text('Hapus data di ponsel ini'));
    expect(find.textContaining('Masih ada 3 entri belum terkirim.'), findsOneWidget);
    expect(fakes.auth.calls, isEmpty);
    await tester.tapAndSettle(button('Hapus data dan 3 entri'));
    expect(fakes.auth.calls, ['erase']);
    expect(fakes.sync.stops, 1);
    expect(fakes.appLock.isForgotten, isTrue);
    expect(find.byType(SignInScreen), findsOneWidget);
    await tester.finish();
  });
}

import 'package:clock/clock.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:garda_lapangan/domain/models/app_failure.dart';
import 'package:garda_lapangan/domain/models/officer_profile.dart';
import 'package:garda_lapangan/domain/models/session_state.dart';
import 'package:garda_lapangan/routing/routes.dart';
import 'package:garda_lapangan/ui/auth/widgets/sign_in_screen.dart';
import 'package:garda_lapangan/ui/security/widgets/devices_screen.dart';
import 'package:garda_lapangan/ui/security/widgets/two_factor_setup_screen.dart';

import '../../../testing/fakes/app_fakes.dart';
import '../../../testing/finders.dart';
import '../../../testing/models/sample_data.dart';

void main() {
  late AppFakes fakes;
  setUp(() => fakes = AppFakes()..sync.isServerReachable = false);

  void testAtNine(String description, Future<void> Function(WidgetTester tester) body) =>
      testWidgets(description, (tester) => withClock(Clock.fixed(SampleData.now), () => body(tester)));

  Future<void> open(WidgetTester tester, String location) async {
    await fakes.pumpApp(tester, location: location);
  }

  testAtNine('changing the password keeps this phone signed in', (tester) async {
    await open(tester, Routes.changePassword);
    expect(fakes.privacy.protectedScreens, 1);
    expect(tester.isEnabled('Perbarui kata sandi'), isFalse);
    await tester.enterText(find.byType(TextField).at(0), 'lama-sekali');
    await tester.enterText(find.byType(TextField).at(1), 'Sandi-Baru-2026');
    await tester.enterText(find.byType(TextField).at(2), 'Sandi-Baru-2026');
    await tester.pumpAndSettle();
    fakes.auth.failure = const AppFailure('Kata sandi lama salah.', code: 'PASSWORD_LAMA_SALAH');
    await tester.tapAndSettle(button('Perbarui kata sandi'));
    expect(find.text('Kata sandi lama salah.'), findsOneWidget);
    await tester.tapAndSettle(button('Perbarui kata sandi'));
    expect(find.text('Kata sandi diperbarui · perangkat lain keluar'), findsOneWidget);
    expect(find.byType(SignInScreen), findsNothing);
    await tester.finish();
  });

  testAtNine('KD7: backup codes are shown once, only their number later', (tester) async {
    await open(tester, Routes.twoFactor);
    expect(find.text('8 dari 10 tersisa'), findsOneWidget);
    await tester.tapAndSettle(button('Buat kode baru'));
    fakes.twoFactor.failure = const AppFailure('Kata sandi salah.');
    await tester.enterText(find.byType(TextField), 'salah');
    await tester.pumpAndSettle();
    await tester.tapAndSettle(button('Buat kode baru').last);
    expect(find.text('Kata sandi salah.'), findsOneWidget);
    fakes.twoFactor.failure = null;
    await tester.enterText(find.byType(TextField), 'benar');
    await tester.pumpAndSettle();
    await tester.tapAndSettle(button('Buat kode baru').last);
    expect(fakes.twoFactor.calls, ['codes benar']);
    expect(find.text('7K2M-9QXT'), findsOneWidget);
    await tester.tapAndSettle(button('Salin semua'));
    expect(fakes.privacy.copied.single.split('\n'), hasLength(10));
    await tester.finish();
    fakes.go(tester, Routes.profile);
    await tester.pumpAndSettle();
    fakes.go(tester, Routes.twoFactor);
    await tester.pumpAndSettle();
    expect(find.text('7K2M-9QXT'), findsNothing);
  });

  testAtNine('an account that must have two-factor cannot switch it off or move it', (tester) async {
    fakes.profile.current = const OfficerProfile(name: 'A', isTwoFactorOn: true, isTwoFactorRequired: true);
    await open(tester, Routes.twoFactor);
    expect(button('Nonaktifkan verifikasi 2 langkah'), findsNothing);
    expect(find.text('Pindah ke HP baru'), findsNothing);
  });

  testAtNine('moving to a new phone switches it off, then sets it up again', (tester) async {
    await open(tester, Routes.twoFactor);
    await tester.tapAndSettle(find.text('Pindah ke HP baru'));
    await tester.enterText(find.byType(TextField), 'benar');
    await tester.pumpAndSettle();
    await tester.tapAndSettle(button('Lanjutkan'));
    expect(fakes.twoFactor.calls, ['disable benar']);
    expect(find.byType(TwoFactorSetupScreen), findsOneWidget);
    await tester.enterText(find.byType(TextField), '123456');
    await tester.pumpAndSettle();
    await tester.reachAndTap(button('Verifikasi & aktifkan'));
    expect(fakes.auth.calls, ['setup', 'confirm 123456']);
    expect(find.text('4HJD-2WPL'), findsOneWidget);
    await tester.finish();
    await tester.tapAndSettle(button('Sudah saya simpan'));
    expect(find.byType(TwoFactorSetupScreen), findsNothing);
    expect(fakes.auth.session, isA<SignedIn>());
  });

  testAtNine('devices: this one cannot be signed out from here, the others can', (tester) async {
    await open(tester, Routes.devices);
    expect(find.text('Perangkat ini'), findsOneWidget);
    expect(button('Cabut'), findsNWidgets(2));
    expect(find.text('Lokasi baru'), findsOneWidget);
    expect(find.text('Banda Aceh · 2 jam lalu'), findsOneWidget);
    await tester.tapAndSettle(button('Cabut').last);
    expect(fakes.devices.revoked, ['s3']);
    expect(find.text('Xiaomi Redmi 12'), findsNothing);
    await tester.finish();
    fakes.devices.failure = const AppFailure('x', isOffline: true);
    await tester.tapAndSettle(button('Keluar dari semua perangkat lain'));
    expect(find.text('Butuh sinyal untuk mencabut sesi.'), findsOneWidget);
    fakes.devices.failure = null;
    await tester.finish();
    await tester.tapAndSettle(button('Keluar dari semua perangkat lain'));
    expect(find.text('Hanya perangkat ini yang masuk.'), findsOneWidget);
    expect(button('Tidak ada sesi lain'), findsOneWidget);
    await tester.finish();
  });

  testAtNine('sign-ins per day, older ones on request, and the way to the devices', (tester) async {
    await open(tester, Routes.signInHistory);
    expect(find.text('Masuk berhasil'), findsOneWidget);
    expect(find.text('Xiaomi Redmi 12 · Medan · kata sandi'), findsOneWidget);
    expect(find.text('KEMARIN'), findsOneWidget);
    await tester.reachAndTap(find.text('Muat lagi'));
    expect(fakes.devices.cursors, [null, 'next']);
    expect(find.text('Keluar'), findsOneWidget);
    expect(find.text('Muat lagi'), findsNothing);
    await tester.tapAndSettle(find.text('Aktivitas'));
    expect(find.text('Profil diperbarui'), findsOneWidget);
    await tester.tapAndSettle(find.textContaining('Cabut sesi lain', findRichText: true));
    expect(find.byType(DevicesScreen), findsOneWidget);
  });
}

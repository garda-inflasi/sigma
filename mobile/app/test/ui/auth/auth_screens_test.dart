import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:garda_lapangan/domain/models/app_failure.dart';
import 'package:garda_lapangan/domain/models/session_state.dart';
import 'package:garda_lapangan/main.dart';
import 'package:garda_lapangan/routing/router.dart';
import 'package:garda_lapangan/ui/auth/widgets/activation_screen.dart';
import 'package:garda_lapangan/ui/auth/widgets/required_password_screen.dart';
import 'package:garda_lapangan/ui/auth/widgets/reset_password_screen.dart';
import 'package:garda_lapangan/ui/auth/widgets/sign_in_screen.dart';
import 'package:garda_lapangan/ui/auth/widgets/two_factor_screen.dart';
import 'package:garda_lapangan/ui/core/ui/floating_nav.dart';
import 'package:garda_lapangan/ui/core/ui/gl_button.dart';
import 'package:garda_lapangan/ui/core/ui/gl_text_field.dart';
import 'package:garda_lapangan/ui/core/ui/otp_field.dart';

import '../../../testing/fakes/app_fakes.dart';
import '../../../testing/finders.dart';

const _linkToken = 'a1b2c3d4e5f6a7b8';
const _password = 'Rahasia-Pasar-2026';

void main() {
  late AppFakes fakes;

  setUp(() => fakes = AppFakes());

  Finder field(String label) =>
      find.descendant(of: find.widgetWithText(GlTextField, label), matching: find.byType(TextField));
  Finder button(String label) => find.widgetWithText(GlButton, label);
  String textIn(WidgetTester tester, String label) => tester.widget<TextField>(field(label)).controller!.text;

  void go(WidgetTester tester, String location) => ProviderScope.containerOf(
    tester.element(find.byType(GardaLapanganApp)),
  ).read(routerProvider).go(location);

  Future<void> signIn(WidgetTester tester, {String password = 'rahasia'}) async {
    await tester.enterText(field('Email'), 'aulia@contoh.go.id');
    await tester.enterText(field('Kata sandi'), password);
    await tester.tap(button('Masuk'));
    await tester.pumpAndSettle();
  }

  group('Masuk', () {
    testWidgets('fills in the last email and greets by first name', (tester) async {
      fakes.auth.email = 'aulia@contoh.go.id';
      await fakes.pumpApp(tester);
      expect(textIn(tester, 'Email'), 'aulia@contoh.go.id');
      expect(find.text('Buka dengan sidik jari'), findsNothing);
      expect(find.text('Masuk dengan Google'), findsNothing);
      await signIn(tester);
      expect(find.byType(FloatingNav), findsOneWidget);
      expect(find.text('Halo, Aulia. Selamat bertugas!'), findsOneWidget);
      await tester.pumpAndSettle(const Duration(seconds: 5));
    });

    testWidgets('empty or malformed input is refused on the phone', (tester) async {
      await fakes.pumpApp(tester);
      await tester.tap(button('Masuk'));
      await tester.pumpAndSettle();
      expect(find.text('Isi email dan kata sandi terlebih dulu.'), findsOneWidget);
      await tester.enterText(field('Email'), 'aulia');
      await tester.enterText(field('Kata sandi'), 'x');
      await tester.tap(button('Masuk'));
      await tester.pumpAndSettle();
      expect(find.text('Format email belum benar.'), findsOneWidget);
      expect(fakes.auth.calls, isEmpty);
    });

    testWidgets('a refusal and a missing signal are shown inline and empty the password', (tester) async {
      await fakes.pumpApp(tester);
      fakes.auth.failure = const AppFailure('Email atau kata sandi salah.', code: 'KREDENSIAL_SALAH');
      await signIn(tester);
      expect(find.text('Email atau kata sandi salah.'), findsOneWidget);
      expect(textIn(tester, 'Kata sandi'), isEmpty);
      fakes.auth.failure = const AppFailure('Tidak ada sinyal.', isOffline: true);
      await signIn(tester);
      expect(find.text('Belum ada sinyal. Masuk pertama kali butuh jaringan.'), findsOneWidget);
    });

    testWidgets('a locked account counts down and then opens again', (tester) async {
      await fakes.pumpApp(tester);
      fakes.auth.failure = const AppFailure('Akun terkunci.', code: 'AKUN_TERKUNCI', retryAfterSeconds: 62);
      await signIn(tester);
      expect(find.textContaining('Akun terkunci. Coba lagi dalam 1:'), findsOneWidget);
      final calls = fakes.auth.calls.length;
      await signIn(tester);
      expect(fakes.auth.calls, hasLength(calls), reason: 'nothing is sent while waiting');
      await tester.pump(const Duration(seconds: 65));
      await tester.pump();
      expect(find.textContaining('Akun terkunci'), findsNothing);
      await signIn(tester);
      expect(fakes.auth.calls, hasLength(calls + 1));
      await tester.pumpAndSettle(const Duration(seconds: 5));
    });

    testWidgets('forgetting the password never tells whether the email exists', (tester) async {
      await fakes.pumpApp(tester);
      await tester.enterText(field('Email'), 'aulia@contoh.go.id');
      await tester.tap(find.text('Lupa kata sandi?'));
      await tester.pumpAndSettle();
      await tester.tap(button('Kirim tautan'));
      await tester.pumpAndSettle();
      expect(fakes.auth.calls, ['forgot aulia@contoh.go.id']);
      expect(find.text('Bila email terdaftar, tautan atur ulang sudah dikirim.'), findsOneWidget);
      expect(find.byType(SignInScreen), findsOneWidget);
      await tester.pumpAndSettle(const Duration(seconds: 5));
    });
  });

  group('Verifikasi 2 langkah', () {
    Future<void> openCode(WidgetTester tester) async {
      fakes.auth.accepted = null;
      await fakes.pumpApp(tester);
      await signIn(tester);
      expect(find.byType(TwoFactorScreen), findsOneWidget);
    }

    testWidgets('M6: nothing else opens before the right code', (tester) async {
      await openCode(tester);
      expect(find.textContaining('untuk aulia@contoh.go.id.'), findsOneWidget);
      go(tester, '/tasks');
      await tester.pumpAndSettle();
      expect(find.byType(FloatingNav), findsNothing);
      expect(textIn(tester, 'Kata sandi'), isEmpty);
    });

    testWidgets('M5: a used code is refused with a clear message, a good one opens Tugas', (tester) async {
      await openCode(tester);
      await tester.enterText(find.byType(TextField).last, '12');
      await tester.tap(button('Verifikasi'));
      await tester.pumpAndSettle();
      expect(find.text('Kode harus 6 digit'), findsOneWidget);
      fakes.auth.failure = const AppFailure('Kode salah. Coba kode terbaru.', code: 'MFA_KODE_SALAH');
      await tester.enterText(find.byType(TextField).last, '123456');
      await tester.tap(button('Verifikasi'));
      await tester.pumpAndSettle();
      expect(find.text('Kode salah. Coba kode terbaru.'), findsOneWidget);
      expect(tester.widget<OtpField>(find.byType(OtpField)).controller.text, isEmpty);
      await tester.enterText(find.byType(TextField).last, '654321');
      await tester.tap(button('Verifikasi'));
      await tester.pumpAndSettle();
      expect(find.byType(FloatingNav), findsOneWidget);
      await tester.pumpAndSettle(const Duration(seconds: 5));
    });

    testWidgets('a backup code has its own field', (tester) async {
      await openCode(tester);
      await tester.tap(find.text('Pakai kode cadangan'));
      await tester.pumpAndSettle();
      expect(find.byType(OtpField), findsNothing);
      await tester.enterText(field('Kode cadangan'), '7K2M-9QXT');
      await tester.pump();
      await tester.tap(button('Verifikasi'));
      await tester.pumpAndSettle();
      expect(fakes.auth.calls.last, 'backup 7K2M-9QXT');
      await tester.pumpAndSettle(const Duration(seconds: 5));
    });

    testWidgets('running out of time returns to Masuk with the reason', (tester) async {
      await openCode(tester);
      fakes.auth.failure = const AppFailure(
        'Waktu verifikasi habis. Masuk lagi.',
        action: OpenScreen('masuk'),
      );
      await tester.enterText(find.byType(TextField).last, '123456');
      await tester.tap(button('Verifikasi'));
      await tester.pumpAndSettle();
      expect(find.byType(TwoFactorScreen), findsNothing);
      expect(find.text('Waktu verifikasi habis. Masuk lagi.'), findsOneWidget);
    });

    testWidgets('the button rides on the keyboard', (tester) async {
      await openCode(tester);
      final before = tester.getBottomLeft(button('Verifikasi')).dy;
      tester.view.viewInsets = const FakeViewPadding(bottom: 300);
      addTearDown(tester.view.resetViewInsets);
      await tester.pumpAndSettle();
      expect(tester.getBottomLeft(button('Verifikasi')).dy, closeTo(before - 300, 1));
    });
  });

  group('Kewajiban', () {
    testWidgets('M7: a forced password change allows only that or signing out', (tester) async {
      fakes.auth.session = const SignedIn('a', requiredAction: RequiredAction.changePassword);
      await fakes.pumpApp(tester);
      for (final location in ['/tasks', '/sync', '/sign-in', '/profile']) {
        go(tester, location);
        await tester.pumpAndSettle();
        expect(find.byType(RequiredPasswordScreen), findsOneWidget, reason: location);
      }
      fakes.auth.failure = const AppFailure('Kata sandi lama salah.', code: 'PASSWORD_LAMA_SALAH');
      await tester.enterText(field('Kata sandi lama'), 'lama');
      await tester.enterText(field('Kata sandi baru'), _password);
      await tester.ensureVisible(field('Ulangi kata sandi baru'));
      await tester.enterText(field('Ulangi kata sandi baru'), _password);
      await tester.pumpAndSettle();
      await tester.tap(button('Perbarui kata sandi'));
      await tester.pumpAndSettle();
      expect(find.text('Kata sandi lama salah.', skipOffstage: false), findsOneWidget);
      await tester.tap(button('Perbarui kata sandi'));
      await tester.pumpAndSettle();
      expect(find.byType(FloatingNav), findsOneWidget);
      await tester.pumpAndSettle(const Duration(seconds: 5));
    });

    testWidgets('a demand during work closes the other screens', (tester) async {
      fakes.auth.session = const SignedIn('a');
      await fakes.pumpApp(tester);
      fakes.auth.sessions.add(const SignedIn('a', requiredAction: RequiredAction.changePassword));
      await tester.pumpAndSettle();
      expect(find.byType(RequiredPasswordScreen), findsOneWidget);
      await tester.tap(button('Keluar'));
      await tester.pumpAndSettle();
      await tester.tap(button('Keluar').last);
      await tester.pumpAndSettle();
      expect(find.byType(SignInScreen), findsOneWidget);
      await tester.pumpAndSettle(const Duration(seconds: 5));
    });

    testWidgets('forced two-factor shows the backup codes before anything opens', (tester) async {
      fakes.auth.session = const SignedIn('a', requiredAction: RequiredAction.enableTwoFactor);
      await fakes.pumpApp(tester);
      await tester.tap(find.bySemanticsLabel('Salin kunci rahasia'));
      expect(fakes.privacy.copied, ['JBSWY3DPEHPK3PXP']);
      await tester.ensureVisible(find.byType(OtpField));
      await tester.enterText(find.byType(TextField), '123456');
      await tester.pump();
      await tester.tap(button('Verifikasi & aktifkan'));
      await tester.pumpAndSettle();
      expect(find.text('7K2M-9QXT'), findsOneWidget);
      expect(find.byType(FloatingNav), findsNothing);
      await tester.tap(button('Sudah saya simpan'));
      await tester.pumpAndSettle();
      expect(find.byType(FloatingNav), findsOneWidget);
      await tester.pumpAndSettle(const Duration(seconds: 5));
    });
  });

  group('Tautan email', () {
    Future<void> fill(WidgetTester tester) async {
      await tester.enterText(field('Kata sandi baru'), _password);
      await tester.enterText(field('Ulangi kata sandi baru'), _password);
      await tester.pumpAndSettle();
    }

    testWidgets('a reset link leads back to Masuk', (tester) async {
      await fakes.pumpApp(tester);
      fakes.links.add(Uri.parse('https://web.example/reset-password?token=$_linkToken'));
      await tester.pumpAndSettle();
      expect(find.byType(ResetPasswordScreen), findsOneWidget);
      await tester.tap(button('Simpan kata sandi'));
      await tester.pumpAndSettle();
      expect(find.text('Kata sandi baru belum memenuhi syarat'), findsOneWidget);
      await fill(tester);
      await tester.tap(button('Simpan kata sandi'));
      await tester.pumpAndSettle();
      expect(fakes.auth.calls, ['reset $_linkToken']);
      expect(find.byType(SignInScreen), findsOneWidget);
      await tester.pumpAndSettle(const Duration(seconds: 5));
    });

    testWidgets('an invitation signs in', (tester) async {
      await fakes.pumpApp(tester);
      fakes.links.add(Uri.parse('https://web.example/aktivasi?token=$_linkToken'));
      await tester.pumpAndSettle();
      expect(find.byType(ActivationScreen), findsOneWidget);
      await fill(tester);
      await tester.tap(button('Aktifkan akun'));
      await tester.pumpAndSettle();
      expect(fakes.auth.calls, ['activate $_linkToken']);
      expect(find.byType(FloatingNav), findsOneWidget);
      await tester.pumpAndSettle(const Duration(seconds: 5));
    });
  });

  group('Keluar', () {
    Future<void> openSheet(WidgetTester tester) async {
      fakes.auth.session = const SignedIn('a');
      await fakes.pumpApp(tester);
      go(tester, '/profile');
      await tester.pumpAndSettle();
      await tester.reachAndTap(find.text('Keluar'));
    }

    testWidgets('all devices need a signal; the sheet stays open without one', (tester) async {
      await openSheet(tester);
      await tester.tap(find.text('Semua perangkat'));
      fakes.auth.failure = const AppFailure('x', isOffline: true);
      await tester.pumpAndSettle();
      await tester.tap(button('Keluar').last);
      await tester.pumpAndSettle();
      expect(find.text('Butuh sinyal untuk keluar dari semua perangkat.'), findsOneWidget);
      expect(find.text('Keluar dari akun?'), findsOneWidget);
      await tester.tap(find.text('HP ini saja'));
      await tester.pumpAndSettle();
      await tester.tap(button('Keluar').last);
      await tester.pumpAndSettle();
      expect(fakes.auth.calls, ['signOutEverywhere', 'signOut']);
      expect(find.byType(SignInScreen), findsOneWidget);
      expect(find.text('Anda telah keluar'), findsOneWidget);
      await tester.pumpAndSettle(const Duration(seconds: 5));
    });
  });

  testWidgets('M4: a session the server ended leads to Masuk with the reason', (tester) async {
    fakes.auth.session = const SignedIn('a');
    await fakes.pumpApp(tester);
    fakes.auth.sessions.add(const SignedOut());
    fakes.auth.notices.add(SessionNotice.ended);
    await tester.pumpAndSettle();
    expect(find.byType(SignInScreen), findsOneWidget);
    expect(find.textContaining('Sesi berakhir.'), findsOneWidget);
    await tester.pumpAndSettle(const Duration(seconds: 5));
  });

  testWidgets('M8: every screen with a secret is private, the others are not', (tester) async {
    fakes.auth.accepted = null;
    await fakes.pumpApp(tester);
    expect(fakes.privacy.protectedScreens, 1);
    await signIn(tester);
    expect(fakes.privacy.protectedScreens, greaterThan(0));
    await tester.enterText(find.byType(TextField).last, '123456');
    await tester.pump();
    await tester.tap(button('Verifikasi'));
    await tester.pumpAndSettle();
    expect(fakes.privacy.protectedScreens, 0);
    await tester.pumpAndSettle(const Duration(seconds: 5));
  });
}

@Tags(['golden'])
library;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:garda_lapangan/domain/models/app_failure.dart';
import 'package:garda_lapangan/domain/models/app_lock.dart';
import 'package:garda_lapangan/domain/models/session_state.dart';
import 'package:garda_lapangan/ui/core/ui/gl_button.dart';

import '../../../testing/fakes/app_fakes.dart';

void main() {
  testWidgets('sign in and code', (tester) async {
    final fakes = AppFakes();
    fakes.auth.email = 'aulia@contoh.go.id';
    await fakes.pumpApp(tester);
    Future<void> signIn() async {
      await tester.enterText(find.byType(TextField).last, 'x');
      await tester.tap(find.widgetWithText(GlButton, 'Masuk'));
      await tester.pumpAndSettle();
    }

    fakes.auth.failure = const AppFailure('Email atau kata sandi salah.');
    await signIn();
    await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/sign_in.png'));
    fakes.auth.accepted = null;
    await signIn();
    await tester.enterText(find.byType(TextField).last, '481');
    await tester.pumpAndSettle();
    await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/two_factor.png'));
    // The caret blinks while the field has focus.
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('sign-in with Google, while locked', (tester) async {
    final fakes = AppFakes();
    fakes.auth
      ..isGoogleOffered = true
      ..email = 'aulia@contoh.go.id'
      ..session = const SignedIn('a');
    fakes.appLock
      ..lock = DeviceLock.biometric
      ..stored = const AppLockSettings(isOn: true)
      ..answer = UnlockResult.cancelled;
    await fakes.pumpApp(tester, padding: const EdgeInsets.only(top: 44, bottom: 20));
    await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/sign_in_google.png'));
  });

  testWidgets('required steps and signing out', (tester) async {
    final fakes = AppFakes();
    fakes.auth.session = const SignedIn('a', requiredAction: RequiredAction.changePassword);
    await fakes.pumpApp(tester);
    await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/required_password.png'));
    await tester.tap(find.widgetWithText(GlButton, 'Keluar'));
    await tester.pumpAndSettle();
    await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/sign_out.png'));
    fakes.auth.sessions.add(const SignedIn('a', requiredAction: RequiredAction.enableTwoFactor));
    await tester.tap(find.widgetWithText(GlButton, 'Batal'));
    await tester.pumpAndSettle();
    await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/required_two_factor.png'));
  });
}

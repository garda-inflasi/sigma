import 'package:flutter_test/flutter_test.dart';
import 'package:garda_lapangan/domain/models/app_failure.dart';
import 'package:garda_lapangan/domain/models/app_lock.dart';
import 'package:garda_lapangan/domain/models/session_state.dart';
import 'package:garda_lapangan/ui/auth/widgets/required_password_screen.dart';
import 'package:garda_lapangan/ui/auth/widgets/sign_in_screen.dart';
import 'package:garda_lapangan/ui/auth/widgets/two_factor_screen.dart';
import 'package:garda_lapangan/ui/core/ui/gl_text_field.dart';
import 'package:garda_lapangan/ui/tasks/widgets/tasks_screen.dart';

import '../../../testing/fakes/app_fakes.dart';
import '../../../testing/finders.dart';

void main() {
  late AppFakes fakes;
  setUp(() => fakes = AppFakes()..auth.isGoogleOffered = true);

  Future<void> choose(WidgetTester tester) async {
    await tester.tapAndSettle(button('Masuk dengan Google'));
    await tester.finish();
  }

  testWidgets('no button when the server or this phone does not offer it', (tester) async {
    fakes.auth.isGoogleOffered = false;
    await fakes.pumpApp(tester);
    expect(button('Masuk dengan Google'), findsNothing);
    expect(find.text('atau'), findsNothing);
  });

  testWidgets('signs in, or goes on to the code, or to what must be done first', (tester) async {
    await fakes.pumpApp(tester);
    await choose(tester);
    expect(find.byType(TasksScreen), findsOneWidget);
    await tester.close();

    fakes.auth
      ..session = const SignedOut()
      ..accepted = null;
    await fakes.pumpApp(tester);
    await choose(tester);
    expect(find.byType(TwoFactorScreen), findsOneWidget);
    expect(find.text('Masukkan 6 digit dari aplikasi autentikator.'), findsOneWidget);
    await tester.close();

    fakes.auth.accepted = const SignedIn('a', requiredAction: RequiredAction.changePassword);
    await fakes.pumpApp(tester);
    await choose(tester);
    expect(find.byType(RequiredPasswordScreen), findsOneWidget);
  });

  testWidgets('N5: closing the picker changes nothing', (tester) async {
    fakes.auth.isGoogleCancelled = true;
    await fakes.pumpApp(tester);
    await choose(tester);
    expect(find.byType(SignInScreen), findsOneWidget);
    expect(find.byType(InlineMessage), findsNothing);
    expect(tester.isEnabled('Masuk dengan Google'), isTrue);
  });

  testWidgets('N6: an account nobody made leads to the coordinator; offline is said', (tester) async {
    const message = 'Akun Google ini belum terdaftar. Hubungi koordinator Anda.';
    await fakes.pumpApp(tester);
    fakes.auth.failure = const AppFailure(message, code: 'AKUN_TIDAK_TERDAFTAR');
    await choose(tester);
    expect(find.text(message), findsOneWidget);
    fakes.auth.failure = const AppFailure('x', isOffline: true);
    await choose(tester);
    expect(find.text('Belum ada sinyal. Masuk pertama kali butuh jaringan.'), findsOneWidget);
  });

  testWidgets('a locked session can go on with the password and its code', (tester) async {
    fakes.appLock
      ..lock = DeviceLock.biometric
      ..stored = const AppLockSettings(isOn: true)
      ..answer = UnlockResult.cancelled;
    fakes.auth
      ..session = const SignedIn('a')
      ..accepted = null;
    await fakes.pumpApp(tester);
    await choose(tester);
    expect(find.byType(TwoFactorScreen), findsOneWidget);
  });
}

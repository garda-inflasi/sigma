import 'package:flutter_test/flutter_test.dart';
import 'package:garda_lapangan/domain/models/app_lock.dart';
import 'package:garda_lapangan/domain/models/app_version.dart';
import 'package:garda_lapangan/domain/models/email_link.dart';
import 'package:garda_lapangan/domain/models/session_state.dart';
import 'package:garda_lapangan/ui/auth/widgets/reset_password_screen.dart';
import 'package:garda_lapangan/ui/auth/widgets/sign_in_screen.dart';
import 'package:garda_lapangan/ui/tasks/widgets/tasks_screen.dart';
import 'package:garda_lapangan/routing/router.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../testing/fakes/app_fakes.dart';
import '../../testing/finders.dart';

const _token = 'a1b2c3d4e5f6a7b8';
final _reset = Uri.parse('https://web.example/reset-password?token=$_token');

void main() {
  late AppFakes fakes;
  setUp(() => fakes = AppFakes()..sync.isServerReachable = false);

  test('N4: only the two pages of our site with exactly one token count', () {
    EmailLink? parse(String link) => EmailLink.parse(Uri.parse(link), host: 'web.example');
    expect(parse('$_reset')?.kind, EmailLinkKind.resetPassword);
    expect(parse('https://web.example/aktivasi?token=$_token')?.kind, EmailLinkKind.activation);
    for (final link in [
      'http://web.example/reset-password?token=$_token',
      'gardalapangan://web.example/reset-password?token=$_token',
      'https://web.example.jahat.id/reset-password?token=$_token',
      'https://jahat.id/reset-password?token=$_token',
      'https://web.example@jahat.id/reset-password?token=$_token',
      'https://x@web.example/reset-password?token=$_token',
      'https://web.example:8443/reset-password?token=$_token',
      'https://web.example/reset-password/?token=$_token',
      'https://web.example/reset-password/x?token=$_token',
      'https://web.example/profile?token=$_token',
      'https://web.example/reset-password',
      'https://web.example/reset-password?token=',
      'https://web.example/reset-password?token=$_token&token=$_token',
      'https://web.example/reset-password?token=$_token&next=/tasks',
      'https://web.example/reset-password?token=%2e%2e%2f%2e%2e%2f%2e%2e%2f%2e%2e%2f',
      'https://web.example/reset-password?token=$_token#x',
    ]) {
      expect(parse(link), isNull, reason: link);
    }
    expect(EmailLink.parse(_reset, host: ''), isNull, reason: 'a build without a site opens no link');
    expect('${parse('$_reset')}', isNot(contains(_token)));
  });

  testWidgets('a link opens its page, and its token stays out of the address', (tester) async {
    await fakes.pumpApp(tester);
    fakes.links.add(Uri.parse('https://jahat.id/reset-password?token=$_token'));
    await tester.pumpAndSettle();
    expect(find.byType(SignInScreen), findsOneWidget);
    fakes.links.add(_reset);
    await tester.pumpAndSettle();
    expect(find.byType(ResetPasswordScreen), findsOneWidget);
    final router = ProviderScope.containerOf(
      tester.element(find.byType(ResetPasswordScreen)),
    ).read(routerProvider);
    expect('${router.routeInformationProvider.value.uri}', '/reset-password');
  });

  testWidgets('the page cannot be reached without a checked link', (tester) async {
    await fakes.pumpApp(tester);
    fakes.go(tester, '/reset-password?token=$_token');
    await tester.pumpAndSettle();
    expect(find.byType(SignInScreen), findsOneWidget);
  });

  testWidgets('while signed in a link changes nothing and says why', (tester) async {
    fakes.auth.session = const SignedIn('a');
    await fakes.pumpApp(tester);
    fakes.links.add(_reset);
    await tester.pump();
    await tester.pump();
    expect(find.text('Keluar dulu dari akun ini untuk memakai tautan itu.'), findsOneWidget);
    expect(find.byType(TasksScreen), findsOneWidget);
    await tester.finish();
  });

  testWidgets('a locked app lets its owner set a forgotten password', (tester) async {
    fakes.appLock
      ..lock = DeviceLock.biometric
      ..stored = const AppLockSettings(isOn: true)
      ..answer = UnlockResult.cancelled;
    fakes.auth.session = const SignedIn('a');
    await fakes.pumpApp(tester);
    fakes.links.add(_reset);
    await tester.pumpAndSettle();
    expect(find.byType(ResetPasswordScreen), findsOneWidget);
  });

  testWidgets('a required update comes before any link', (tester) async {
    fakes.versions.version = const AppVersion(isUpdateRequired: true, message: 'Perbarui dulu.');
    await fakes.pumpApp(tester);
    fakes.links.add(_reset);
    await tester.pumpAndSettle();
    expect(find.text('Perbarui dulu.'), findsOneWidget);
  });
}

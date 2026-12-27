import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:garda_lapangan/domain/models/app_failure.dart';
import 'package:garda_lapangan/domain/models/app_version.dart';
import 'package:garda_lapangan/domain/models/session_state.dart';
import 'package:garda_lapangan/main.dart';
import 'package:garda_lapangan/routing/router.dart';
import 'package:garda_lapangan/ui/auth/widgets/sign_in_screen.dart';
import 'package:garda_lapangan/ui/core/ui/floating_nav.dart';
import 'package:garda_lapangan/ui/core/ui/gl_button.dart';

import '../../../testing/fakes/app_fakes.dart';
import '../../../testing/fakes/fake_app_version_repository.dart';
import '../../../testing/fakes/fake_auth_repository.dart';

void main() {
  late FakeAppVersionRepository versions;
  late FakeAuthRepository auth;

  late AppFakes fakes;

  setUp(() {
    fakes = AppFakes();
    versions = fakes.versions;
    auth = fakes.auth;
  });

  Future<void> pumpApp(WidgetTester tester) => fakes.pumpApp(tester);

  testWidgets('a stored session opens Tugas, no session opens Masuk', (tester) async {
    auth.session = const SignedIn('a');
    await pumpApp(tester);
    expect(find.byType(FloatingNav), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
    auth.session = const SignedOut();
    await pumpApp(tester);
    expect(find.byType(SignInScreen), findsOneWidget);
  });

  testWidgets('a required update without a store link shows the message and no button', (tester) async {
    auth.session = const SignedIn('a');
    versions.version = const AppVersion(isUpdateRequired: true, message: 'Ambil versi baru di kantor.');
    await pumpApp(tester);
    expect(find.text('Ambil versi baru di kantor.'), findsOneWidget);
    expect(find.byType(GlButton), findsNothing);
  });

  testWidgets('a refusal of any request opens the update screen from anywhere', (tester) async {
    auth.session = const SignedIn('a');
    await pumpApp(tester);
    versions.requiredUpdates.add(const AppVersion(isUpdateRequired: true, storeUrl: 'https://toko.example'));
    await tester.pumpAndSettle();
    expect(find.text('Perbarui'), findsOneWidget);
    expect(find.text('Harga yang belum terkirim tetap aman di HP ini.'), findsOneWidget);
  });

  testWidgets('a newer version can be postponed', (tester) async {
    auth.session = const SignedIn('a');
    versions.version = const AppVersion(offeredVersion: '1.10.0');
    await pumpApp(tester);
    expect(find.text('Versi 1.10.0 tersedia'), findsOneWidget);
    await tester.tap(find.text('Nanti'));
    await tester.pumpAndSettle();
    expect(versions.postponed, ['1.10.0']);
    expect(find.byType(FloatingNav), findsOneWidget);
  });

  testWidgets('a failure shows its message and can be retried', (tester) async {
    versions.failure = const AppFailure('Penyimpanan ponsel penuh.');
    await pumpApp(tester);
    expect(find.text('Penyimpanan ponsel penuh.'), findsOneWidget);
    versions.failure = null;
    await tester.tap(find.text('Coba lagi'));
    await tester.pumpAndSettle();
    expect(find.byType(SignInScreen), findsOneWidget);
  });

  testWidgets('a blocked version stays blocked while the check cannot answer', (tester) async {
    auth.session = const SignedIn('a');
    versions.last = const AppVersion(isUpdateRequired: true);
    versions.version = versions.last;
    await pumpApp(tester);
    expect(find.text('Perbarui aplikasi'), findsOneWidget);
  });

  testWidgets('a foreign link opens the start', (tester) async {
    await pumpApp(tester);
    final context = tester.element(find.byType(GardaLapanganApp));
    ProviderScope.containerOf(context).read(routerProvider).go('/not/a/page?token=x');
    await tester.pumpAndSettle();
    expect(find.byType(SignInScreen), findsOneWidget);
  });
}

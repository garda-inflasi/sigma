import 'package:clock/clock.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:garda_lapangan/domain/models/app_lock.dart';
import 'package:garda_lapangan/domain/models/app_notification.dart';
import 'package:garda_lapangan/domain/models/session_state.dart';
import 'package:garda_lapangan/routing/routes.dart';
import 'package:garda_lapangan/ui/auth/widgets/sign_in_screen.dart';
import 'package:garda_lapangan/ui/code_of_conduct/widgets/code_of_conduct_screen.dart';
import 'package:garda_lapangan/ui/conflict/widgets/conflict_screen.dart';
import 'package:garda_lapangan/ui/history/widgets/history_screen.dart';
import 'package:garda_lapangan/ui/tasks/widgets/task_detail_sheet.dart';
import 'package:garda_lapangan/ui/tasks/widgets/tasks_screen.dart';

import '../../testing/fakes/app_fakes.dart';
import '../../testing/finders.dart';
import '../../testing/models/sample_data.dart';

void main() {
  late AppFakes fakes;
  setUp(() => fakes = AppFakes()..sync.isServerReachable = false);

  void testAtNine(String description, Future<void> Function(WidgetTester tester) body, {String? tags}) =>
      testWidgets(
        description,
        (tester) => withClock(Clock.fixed(SampleData.now), () => body(tester)),
        tags: tags,
      );

  AppNotification notification(String type, {String id = 'pny', String key = 'k-1'}) =>
      AppNotification.fromMessage({'type': type, 'id': id, 'kunci': key}, message: 'Ada kabar.');

  /// The sheet of a task waits a moment for its tab.
  Future<void> settle(WidgetTester tester) async {
    await tester.pumpAndSettle();
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();
  }

  final screens = <String, Type>{
    'TUGAS_BARU': TaskDetailSheet,
    'TUGAS_TENGGAT': TaskDetailSheet,
    'HARGA_DITOLAK': HistoryScreen,
    'HARGA_KONFLIK': ConflictScreen,
    'KODE_ETIK_BARU': CodeOfConductScreen,
  };

  for (final MapEntry(key: type, value: screen) in screens.entries) {
    testAtNine('N1: $type opens its screen from closed, background and foreground', (tester) async {
      fakes.push.first = notification(type);
      fakes.auth.session = const SignedIn('a');
      await fakes.pumpApp(tester);
      await settle(tester);
      expect(find.byType(screen), findsOneWidget, reason: 'closed');
      await tester.finish();
      await tester.close();

      fakes.push.first = null;
      await fakes.pumpApp(tester, location: Routes.priceEntry);
      fakes.push.opened.add(notification(type));
      await settle(tester);
      expect(find.byType(screen), findsOneWidget, reason: 'background');
      await tester.finish();
      await tester.close();

      await fakes.pumpApp(tester, location: Routes.priceEntry);
      fakes.push.received.add(notification(type));
      await tester.pump();
      await tester.pump();
      expect(find.byType(screen), findsNothing);
      await tester.tap(find.text('Buka'));
      await settle(tester);
      expect(find.byType(screen), findsOneWidget, reason: 'foreground');
      await tester.finish();
      await tester.close();
    });
  }

  testAtNine('refused prices open as a list; a conflict on the server is brought here', (tester) async {
    await fakes.pumpApp(tester, location: Routes.tasks);
    fakes.push.opened.add(notification('HARGA_DITOLAK', id: '29'));
    await tester.pumpAndSettle();
    expect(find.text('Ditolak  ✕'), findsOneWidget);
    fakes.push.opened.add(notification('HARGA_KONFLIK', id: '41'));
    await tester.pumpAndSettle();
    expect(fakes.prices.openedServerEntries, ['41']);
  });

  testAtNine('an unknown kind only opens the start', (tester) async {
    await fakes.pumpApp(tester, location: Routes.profile);
    fakes.push.opened.add(notification('LAIN'));
    await settle(tester);
    expect(find.byType(TasksScreen), findsOneWidget);
    expect(find.byType(TaskDetailSheet), findsNothing);
  });

  test('strange values of a message are left out', () {
    final strange = AppNotification.fromMessage({'type': 7, 'id': '../rahasia?x=1', 'kunci': 'a' * 65});
    expect((strange.kind, strange.targetId, strange.key), (null, null, null));
  });

  testAtNine('N2: without a session nothing opens, also not after somebody signs in', (tester) async {
    fakes.push.first = notification('TUGAS_BARU');
    await fakes.pumpApp(tester);
    expect(find.byType(SignInScreen), findsOneWidget);
    fakes.auth.sessions.add(fakes.auth.session = const SignedIn('b'));
    await settle(tester);
    expect(find.byType(TasksScreen), findsOneWidget);
    expect(find.byType(TaskDetailSheet), findsNothing);
  });

  testAtNine('a locked app opens the target only after unlocking', (tester) async {
    fakes.appLock
      ..lock = DeviceLock.biometric
      ..stored = const AppLockSettings(isOn: true)
      ..answer = UnlockResult.cancelled;
    fakes.auth.session = const SignedIn('a');
    fakes.push.first = notification('KODE_ETIK_BARU');
    await fakes.pumpApp(tester);
    expect(find.byType(SignInScreen), findsOneWidget);
    fakes.appLock.answer = UnlockResult.unlocked;
    await tester.tapAndSettle(find.text('Buka dengan sidik jari'));
    expect(find.byType(CodeOfConductScreen), findsOneWidget);
  });

  testAtNine('the phone is registered while signed in and forgotten when that ends', (tester) async {
    await fakes.pumpApp(tester);
    expect(fakes.push.calls, isEmpty);
    fakes.auth.sessions.add(fakes.auth.session = const SignedIn('a'));
    await tester.pumpAndSettle();
    expect(fakes.push.calls, ['register']);
    // Another account on the same phone: the address of the first one dies before the new one is registered.
    fakes.auth.sessions.add(fakes.auth.session = const SignedIn('b'));
    await tester.pumpAndSettle();
    expect(fakes.push.calls, ['register', 'forget', 'register']);
    fakes.auth.sessions.add(fakes.auth.session = const SignedOut());
    await tester.pumpAndSettle();
    expect(fakes.push.calls.last, 'forget');
  });

  testAtNine('the sheet of the permission', (tester) async {
    fakes.push.shouldAsk = true;
    await fakes.pumpApp(tester, location: Routes.tasks);
    await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/push_permission.png'));
  }, tags: 'golden');

  testAtNine('permission is asked once, with a reason, and may be refused', (tester) async {
    fakes.push.shouldAsk = true;
    await fakes.pumpApp(tester, location: Routes.tasks);
    expect(find.textContaining('Tanpa izin ini, aplikasi tetap bisa dipakai'), findsOneWidget);
    await tester.tapAndSettle(button('Nanti saja'));
    expect(fakes.push.answer, isFalse);
    expect(find.byType(TasksScreen), findsOneWidget);
  });
}

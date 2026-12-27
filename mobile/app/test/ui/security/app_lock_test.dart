import 'package:clock/clock.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:garda_lapangan/domain/models/app_lock.dart';
import 'package:garda_lapangan/domain/models/session_state.dart';
import 'package:garda_lapangan/routing/routes.dart';
import 'package:garda_lapangan/ui/auth/widgets/sign_in_screen.dart';
import 'package:garda_lapangan/ui/core/ui/brand.dart';
import 'package:garda_lapangan/ui/core/ui/choices.dart';
import 'package:garda_lapangan/ui/history/widgets/history_screen.dart';
import 'package:garda_lapangan/ui/tasks/widgets/tasks_screen.dart';

import '../../../testing/fakes/app_fakes.dart';
import '../../../testing/finders.dart';
import '../../../testing/models/sample_data.dart';

void main() {
  late AppFakes fakes;
  late DateTime now;

  setUp(() {
    now = SampleData.now;
    fakes = AppFakes()..sync.isServerReachable = false;
    fakes.appLock
      ..lock = DeviceLock.biometric
      ..stored = const AppLockSettings(isOn: true);
  });

  void testLock(String description, Future<void> Function(WidgetTester tester) body) =>
      testWidgets(description, (tester) => withClock(Clock(() => now), () => body(tester)));

  void move(WidgetTester tester, List<AppLifecycleState> states) =>
      states.forEach(tester.binding.handleAppLifecycleStateChanged);

  void leave(WidgetTester tester) =>
      move(tester, const [AppLifecycleState.inactive, AppLifecycleState.hidden, AppLifecycleState.paused]);

  void comeBack(WidgetTester tester) =>
      move(tester, const [AppLifecycleState.hidden, AppLifecycleState.inactive, AppLifecycleState.resumed]);

  /// Leaves for [away] and returns.
  Future<void> away(WidgetTester tester, Duration away) async {
    leave(tester);
    await tester.pump();
    now = now.add(away);
    comeBack(tester);
    await tester.pumpAndSettle(const Duration(seconds: 1));
  }

  /// The start asks by itself, and the fake lets the officer in.
  Future<void> openUnlocked(WidgetTester tester, {String location = Routes.tasks}) async {
    await fakes.pumpApp(tester, location: location);
    expect(fakes.auth.calls.take(2), ['lock', 'unlock']);
    fakes.auth.calls.clear();
    fakes.appLock.reasons.clear();
  }

  testLock('a start is locked until the phone knows its owner', (tester) async {
    fakes.appLock.answer = UnlockResult.cancelled;
    await fakes.pumpApp(tester, location: Routes.tasks);
    expect(find.byType(SignInScreen), findsOneWidget);
    expect(fakes.appLock.reasons, hasLength(1), reason: 'it asks once by itself');
    // A cancelled prompt says nothing and can be opened again.
    fakes.appLock.answer = UnlockResult.unlocked;
    await tester.tapAndSettle(find.text('Buka dengan sidik jari'));
    expect(find.byType(TasksScreen), findsOneWidget);
  });

  testLock('K3: locks after the chosen time, never before, and goes back to the same place', (tester) async {
    await openUnlocked(tester, location: Routes.history);
    await away(tester, const Duration(seconds: 59));
    expect(fakes.auth.calls, isEmpty);
    fakes.appLock.answer = UnlockResult.cancelled;
    await away(tester, const Duration(seconds: 61));
    expect(fakes.auth.session, isA<SessionLocked>());
    expect(find.byType(HistoryScreen), findsNothing);
    fakes.appLock.answer = UnlockResult.unlocked;
    await tester.tapAndSettle(find.text('Buka dengan sidik jari'));
    expect(find.byType(HistoryScreen), findsOneWidget);
  });

  testLock('K3: the content is covered from leaving until the decision, also in the preview', (tester) async {
    await openUnlocked(tester);
    expect(fakes.appLock.isPreviewHidden, isTrue);
    leave(tester);
    comeBack(tester);
    leave(tester);
    await tester.pump();
    move(tester, const [AppLifecycleState.hidden]);
    now = now.add(const Duration(minutes: 5));
    fakes.appLock.answer = UnlockResult.cancelled;
    move(tester, const [AppLifecycleState.inactive]);
    await tester.pump();
    expect(find.byType(AppLogo).hitTestable(), findsWidgets);
    move(tester, const [AppLifecycleState.resumed]);
    await tester.pumpAndSettle(const Duration(seconds: 1));
    expect(find.byType(TasksScreen), findsNothing);
  });

  testLock('a clock that was turned back locks', (tester) async {
    await openUnlocked(tester);
    fakes.appLock.answer = UnlockResult.cancelled;
    await away(tester, const Duration(hours: -3));
    expect(fakes.auth.session, isA<SessionLocked>());
  });

  testLock('KD2: with unsent prices the lock is on and cannot be switched off', (tester) async {
    fakes.appLock.stored = const AppLockSettings();
    fakes.sync.hold(SampleData.queue());
    await openUnlocked(tester, location: Routes.appLock);
    expect(find.text('Tidak bisa dimatikan selama masih ada entri di HP'), findsOneWidget);
    expect(tester.widget<GlSwitchRow>(find.byType(GlSwitchRow)).onChanged, isNull);
    expect(tester.widget<GlSwitchRow>(find.byType(GlSwitchRow)).isOn, isTrue);
  });

  testLock('a phone without a PIN is explained and never blocks recording', (tester) async {
    fakes.appLock.lock = DeviceLock.none;
    fakes.sync.hold(SampleData.queue());
    await fakes.pumpApp(tester, location: Routes.appLock);
    expect(fakes.auth.calls, isEmpty);
    expect(find.textContaining('Anda tetap bisa mencatat harga tanpa itu.'), findsOneWidget);
    await tester.reachAndTap(button('Buka pengaturan HP'));
    expect(fakes.appLock.openedSettings, 1);
    await away(tester, const Duration(hours: 1));
    expect(fakes.auth.calls, isEmpty);
  });

  testLock('switching on and off asks for the owner first', (tester) async {
    fakes.appLock.stored = const AppLockSettings();
    await fakes.pumpApp(tester, location: Routes.appLock);
    fakes.appLock.answer = UnlockResult.cancelled;
    await tester.tapAndSettle(find.byType(GlSwitchRow));
    expect(fakes.appLock.stored.isOn, isFalse);
    fakes.appLock.answer = UnlockResult.unlocked;
    await tester.tapAndSettle(find.byType(GlSwitchRow));
    expect(fakes.appLock.stored.isOn, isTrue);
    await tester.finish();
    await tester.reachAndTap(find.text('Setelah 5 menit di latar belakang'));
    expect(fakes.appLock.stored.delay, LockDelay.fiveMinutes);
    await away(tester, const Duration(minutes: 4));
    expect(fakes.auth.calls, isEmpty);
  });

  testLock('a phone that cannot check any more leads to the password and keeps the queue', (tester) async {
    fakes.sync.hold(SampleData.queue());
    fakes.appLock.answer = UnlockResult.unavailable;
    await fakes.pumpApp(tester, location: Routes.tasks);
    expect(
      find.text('HP ini belum bisa memeriksa sidik jari atau PIN. Masuk dengan kata sandi.'),
      findsOneWidget,
    );
    await tester.finish();
    await tester.enterText(find.byType(TextField).at(0), SampleData.officerEmail);
    await tester.enterText(find.byType(TextField).at(1), 'kata-sandi');
    await tester.pumpAndSettle();
    await tester.tapAndSettle(button('Masuk'));
    expect(find.byType(TasksScreen), findsOneWidget);
    expect(fakes.sync.queue.entries, hasLength(3));
  });
}

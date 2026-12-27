@Tags(['golden'])
library;

import 'package:clock/clock.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:garda_lapangan/domain/models/app_failure.dart';
import 'package:garda_lapangan/domain/models/app_lock.dart';
import 'package:garda_lapangan/domain/models/network_state.dart';
import 'package:garda_lapangan/domain/models/sync_overview.dart';
import 'package:garda_lapangan/routing/routes.dart';

import '../../../testing/fakes/app_fakes.dart';
import '../../../testing/fakes/fake_sync_repository.dart';
import '../../../testing/finders.dart';
import '../../../testing/models/sample_data.dart';

/// Each picture has the content of its reference in `docs/tasks-app/acuan/`, as far as the server allows.
void main() {
  late AppFakes fakes;
  setUp(() {
    fakes = AppFakes();
    fakes.sync
      ..isServerReachable = false
      ..network = NetworkState.offline
      ..hold(SampleData.queue());
  });

  void testAtNine(String description, Future<void> Function(WidgetTester tester) body) =>
      testWidgets(description, (tester) => withClock(Clock.fixed(SampleData.now), () => body(tester)));

  Future<void> open(WidgetTester tester, String location) =>
      fakes.pumpApp(tester, location: location, padding: const EdgeInsets.only(top: 44, bottom: 20));

  Future<void> compare(String name) =>
      expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/$name.png'));

  testAtNine('tasks, online and without any', (tester) async {
    fakes = AppFakes();
    await open(tester, Routes.tasks);
    await compare('tasks_online');
    await tester.close();
    fakes.tasks.tasks = [];
    await open(tester, Routes.tasks);
    await compare('tasks_empty');
  });

  testAtNine('tasks and checklist', (tester) async {
    await open(tester, Routes.tasks);
    await compare('tasks_offline');
    await tester.tapAndSettle(find.text('Pasar Peunayong'));
    await compare('task_detail');
  });

  testAtNine('input', (tester) async {
    await open(tester, Routes.priceEntry);
    await compare('input_empty');
    await tester.typePrice('68000');
    await compare('input_filled');
    await tester.tapAndSettle(find.bySemanticsLabel('Ciutkan keypad'));
    await compare('input_collapsed');
    await tester.tapAndSettle(find.text('Lokasi'));
    await compare('location');
    await tester.tapAt(const Offset(195, 20));
    await tester.pumpAndSettle();
    await tester.tapAndSettle(find.text('Foto bukti'));
    await compare('photo');
    await tester.tapAt(const Offset(195, 20));
    await tester.pumpAndSettle();
    await tester.tapAndSettle(find.text('Ganti'));
    await compare('commodity');
  });

  testAtNine('code of conduct', (tester) async {
    fakes.prices.failure = const AppFailure('x', code: 'KODE_ETIK_BELUM', action: OpenScreen('kode-etik'));
    await open(tester, Routes.priceEntry);
    await tester.typePrice('68000');
    await tester.tapAndSettle(button('Simpan ke perangkat'));
    await compare('code_of_conduct_sheet');
    await tester.close();
    await fakes.codeOfConduct.accept('v1.0');
    await open(tester, Routes.codeOfConduct);
    await compare('code_of_conduct');
  });

  testAtNine('sync', (tester) async {
    await open(tester, Routes.sync);
    await compare('sync_offline');
    fakes.sync
      ..network = NetworkState.wifi
      ..queue = FakeSyncRepository.overview(SampleData.queue(), isRunning: true, sent: 1);
    await tester.finish();
    await compare('sync_running');
    fakes.sync.queue = SyncOverview(lastSyncedAt: SampleData.today(9, 31));
    await tester.pumpAndSettle();
    await compare('sync_done');
  });

  testAtNine('conflict and signing out', (tester) async {
    fakes.sync.hold([SampleData.conflict()]);
    await open(tester, Routes.conflicts);
    await compare('conflict');
    fakes.sync.hold(SampleData.queue());
    fakes.go(tester, Routes.profile);
    await tester.pumpAndSettle();
    await tester.reachAndTap(find.text('Keluar'));
    await compare('sign_out_unsent');
  });

  testAtNine('history and details', (tester) async {
    fakes.sync.hold([SampleData.conflict(), ...SampleData.queue()]);
    await open(tester, Routes.history);
    await compare('history');
    await tester.reachAndTap(find.text('Telur Ayam Ras'));
    await compare('entry_photo_failed');
    await tester.tapAt(const Offset(195, 20));
    await tester.pumpAndSettle();
    await tester.reachAndTap(find.text('Bawang Putih'));
    await compare('entry_rejected');
  });

  testAtNine('profile', (tester) async {
    fakes.sync
      ..network = NetworkState.wifi
      ..hold(SampleData.queue());
    await open(tester, Routes.profile);
    await compare('profile');
    await tester.ensureVisible(find.text('Keluar'));
    await tester.pumpAndSettle();
    await compare('profile_end');
    fakes.go(tester, Routes.editProfile);
    await tester.pumpAndSettle();
    await compare('edit_profile');
  });

  testAtNine('security', (tester) async {
    fakes.appLock.lock = DeviceLock.biometric;
    fakes.sync
      ..network = NetworkState.wifi
      ..hold([]);
    for (final (location, name) in [
      (Routes.changePassword, 'change_password'),
      (Routes.twoFactor, 'two_factor_settings'),
      (Routes.twoFactorSetup, 'two_factor_setup'),
      (Routes.devices, 'devices'),
      (Routes.signInHistory, 'sign_in_history'),
      (Routes.appLock, 'app_lock'),
    ]) {
      await open(tester, location);
      await compare(name);
      await tester.close();
    }
    await open(tester, Routes.twoFactor);
    await tester.tapAndSettle(button('Nonaktifkan verifikasi 2 langkah'));
    await compare('two_factor_disable');
    await tester.close();
    fakes.appLock
      ..stored = const AppLockSettings(isOn: true)
      ..answer = UnlockResult.cancelled;
    await open(tester, Routes.tasks);
    await compare('locked');
    await tester.close();
  });

  testAtNine('first download', (tester) async {
    fakes.referenceData
      ..stored = null
      ..failure = const AppFailure('x', isOffline: true);
    await open(tester, Routes.tasks);
    await compare('initial_sync');
  });
}

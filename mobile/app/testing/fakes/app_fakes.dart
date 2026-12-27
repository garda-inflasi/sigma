import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:garda_lapangan/data/repositories/app_version/app_version_repository.dart';
import 'package:garda_lapangan/data/repositories/auth/auth_repository.dart';
import 'package:garda_lapangan/data/repositories/code_of_conduct/code_of_conduct_repository.dart';
import 'package:garda_lapangan/data/repositories/conflict/conflict_repository.dart';
import 'package:garda_lapangan/data/repositories/device/device_privacy_repository.dart';
import 'package:garda_lapangan/data/repositories/history/history_repository.dart';
import 'package:garda_lapangan/data/repositories/performance/performance_repository.dart';
import 'package:garda_lapangan/data/repositories/price/price_repository.dart';
import 'package:garda_lapangan/data/repositories/profile/profile_repository.dart';
import 'package:garda_lapangan/data/repositories/push/push_repository.dart';
import 'package:garda_lapangan/data/repositories/reference_data/reference_data_repository.dart';
import 'package:garda_lapangan/data/repositories/security/app_lock_repository.dart';
import 'package:garda_lapangan/data/repositories/security/session_repository.dart';
import 'package:garda_lapangan/data/repositories/security/two_factor_repository.dart';
import 'package:garda_lapangan/data/repositories/sync/sync_repository.dart';
import 'package:garda_lapangan/data/repositories/tasks/task_repository.dart';
import 'package:garda_lapangan/domain/models/session_state.dart';
import 'package:garda_lapangan/main.dart';
import 'package:garda_lapangan/routing/deep_link_router.dart';
import 'package:garda_lapangan/routing/router.dart';

import '../app_tester.dart';
import 'fake_app_lock_repository.dart';
import 'fake_app_version_repository.dart';
import 'fake_auth_repository.dart';
import 'fake_code_of_conduct_repository.dart';
import 'fake_conflict_repository.dart';
import 'fake_device_privacy_repository.dart';
import 'fake_history_repository.dart';
import 'fake_performance_repository.dart';
import 'fake_price_repository.dart';
import 'fake_profile_repository.dart';
import 'fake_push_repository.dart';
import 'fake_reference_data_repository.dart';
import 'fake_session_repository.dart';
import 'fake_sync_repository.dart';
import 'fake_task_repository.dart';
import 'fake_two_factor_repository.dart';

/// The whole app on fakes of all repositories. What is saved shows up in the queue and in the checklist.
class AppFakes {
  final versions = FakeAppVersionRepository();
  final auth = FakeAuthRepository();
  final privacy = FakeDevicePrivacyRepository();
  final referenceData = FakeReferenceDataRepository();
  final codeOfConduct = FakeCodeOfConductRepository();
  final sync = FakeSyncRepository();
  final tasks = FakeTaskRepository();
  final history = FakeHistoryRepository();
  final performance = FakePerformanceRepository();
  final profile = FakeProfileRepository();
  final devices = FakeSessionRepository();
  final twoFactor = FakeTwoFactorRepository();
  final appLock = FakeAppLockRepository();
  final push = FakePushRepository();

  /// Links the phone gives to the app; the site of the emails is `web.example`.
  final links = StreamController<Uri>.broadcast();
  late final prices = FakePriceRepository((entry) {
    if (tasks.items.containsKey('pny')) {
      tasks.record('pny', entry.commodityId, entry.price, entry.localId);
    }
    sync.hold([
      for (final known in sync.queue.entries)
        if (known.localId != entry.localId) known,
      entry,
    ]);
  });
  late final conflicts = FakeConflictRepository(
    (localId) => sync.hold([
      for (final entry in sync.queue.entries)
        if (entry.localId != localId) entry,
    ]),
  );

  /// Opens the app; with [location] signed in and on that screen.
  Future<void> pumpApp(
    WidgetTester tester, {
    String? location,
    Object? extra,
    Size size = const Size(390, 844),
    EdgeInsets padding = EdgeInsets.zero,
  }) async {
    tester.usePhone(size: size, padding: padding);
    if (location != null) auth.session = const SignedIn('a', accountName: 'Aulia Rahman');
    // No motion, so nothing repeats forever.
    tester.platformDispatcher.accessibilityFeaturesTestValue = const FakeAccessibilityFeatures(
      disableAnimations: true,
    );
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          appVersionRepositoryProvider.overrideWithValue(versions),
          authRepositoryProvider.overrideWithValue(auth),
          devicePrivacyRepositoryProvider.overrideWithValue(privacy),
          referenceDataRepositoryProvider.overrideWithValue(referenceData),
          codeOfConductRepositoryProvider.overrideWithValue(codeOfConduct),
          syncRepositoryProvider.overrideWithValue(sync),
          taskRepositoryProvider.overrideWithValue(tasks),
          priceRepositoryProvider.overrideWithValue(prices),
          conflictRepositoryProvider.overrideWithValue(conflicts),
          historyRepositoryProvider.overrideWithValue(history),
          performanceRepositoryProvider.overrideWithValue(performance),
          profileRepositoryProvider.overrideWithValue(profile),
          sessionRepositoryProvider.overrideWithValue(devices),
          twoFactorRepositoryProvider.overrideWithValue(twoFactor),
          appLockRepositoryProvider.overrideWithValue(appLock),
          pushRepositoryProvider.overrideWithValue(push),
          deepLinksProvider.overrideWithValue(() => links.stream),
          publicHostProvider.overrideWithValue('web.example'),
        ],
        child: const GardaLapanganApp(),
      ),
    );
    await tester.pumpAndSettle();
    if (location == null) return;
    go(tester, location, extra: extra);
    await tester.pumpAndSettle();
  }

  void go(WidgetTester tester, String location, {Object? extra}) => ProviderScope.containerOf(
    tester.element(find.byType(GardaLapanganApp)),
  ).read(routerProvider).go(location, extra: extra);
}

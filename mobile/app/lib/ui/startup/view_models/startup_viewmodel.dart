import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../data/repositories/app_version/app_version_repository.dart';
import '../../../data/repositories/auth/auth_repository.dart';
import '../../../data/repositories/reference_data/reference_data_repository.dart';
import '../../../domain/models/app_failure.dart';
import '../../../domain/models/app_version.dart';
import '../../../domain/models/session_state.dart';
import '../../core/view_models/app_lock_viewmodel.dart';

class StartupState {
  const StartupState({required this.version, required this.session, this.needsInitialSync = false});

  final AppVersion version;
  final SessionState session;

  /// Signed in, but the markets of this account were never downloaded.
  final bool needsInitialSync;
}

/// What must be known before the first screen. The router guard reads it.
final startupViewModelProvider = AsyncNotifierProvider<StartupViewModel, StartupState>(
  StartupViewModel.new,
  retry: (_, _) => null,
);

class StartupViewModel extends AsyncNotifier<StartupState> {
  int _sessionChanges = 0;

  @override
  Future<StartupState> build() async {
    final versions = ref.watch(appVersionRepositoryProvider);
    final auth = ref.watch(authRepositoryProvider);
    final blocked = versions.watchRequiredUpdates().listen(_show, onError: (_) {});
    ref.onDispose(blocked.cancel);
    if (await auth.restoreSession() is SignedIn) {
      await ref.read(appLockViewModelProvider.notifier).lockAtStart();
    }
    final sessions = auth.watchSession().listen(_showSession);
    ref.onDispose(sessions.cancel);
    final session = auth.session;
    final version = await versions.lastKnown();
    // The first screen never waits for the network.
    unawaited(_checkVersion(versions));
    return StartupState(
      version: version,
      session: session,
      needsInitialSync: await _needsInitialSync(session),
    );
  }

  void retry() => ref.invalidateSelf();

  /// "Nanti": this version is not offered again.
  Future<void> postponeUpdate() async {
    final current = state.value;
    final offered = current?.version.offeredVersion;
    if (current == null || offered == null) return;
    await ref.read(appVersionRepositoryProvider).postpone(offered);
    _update(version: const AppVersion());
  }

  void finishInitialSync() => _update(needsInitialSync: false);

  Future<void> openStore() async {
    final storeUrl = state.value?.version.storeUrl;
    if (storeUrl != null) await ref.read(appVersionRepositoryProvider).openStore(storeUrl);
  }

  Future<void> _checkVersion(AppVersionRepository versions) async {
    try {
      final version = await versions.check();
      await future;
      if (ref.mounted) _show(version);
    } on Exception {
      // The last known answer keeps counting.
    }
  }

  Future<void> _showSession(SessionState session) async {
    final change = ++_sessionChanges;
    final needsInitialSync = await _needsInitialSync(session);
    // Something else may have happened to the session meanwhile.
    if (ref.mounted && change == _sessionChanges) {
      _update(session: session, needsInitialSync: needsInitialSync);
    }
  }

  Future<bool> _needsInitialSync(SessionState session) async {
    if (session is! SignedIn || session.requiredAction != null) return false;
    final referenceData = ref.read(referenceDataRepositoryProvider);
    try {
      if (await referenceData.cached() == null) return true;
    } on AppFailure {
      return true;
    }
    // Fresh data comes when it comes; the old one is good enough to start with.
    referenceData.load().ignore();
    return false;
  }

  void _show(AppVersion version) => _update(version: version);

  void _update({AppVersion? version, SessionState? session, bool? needsInitialSync}) {
    final current = state.value;
    state = AsyncData(
      StartupState(
        version: version ?? current?.version ?? const AppVersion(),
        session: session ?? current?.session ?? const SignedOut(),
        needsInitialSync: needsInitialSync ?? current?.needsInitialSync ?? false,
      ),
    );
  }
}

import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';

import '../data/repositories/price/price_repository.dart';
import '../data/repositories/push/push_repository.dart';
import '../domain/models/app_failure.dart';
import '../domain/models/app_notification.dart';
import '../domain/models/history.dart';
import '../domain/models/session_state.dart';
import '../domain/models/task.dart';
import '../ui/startup/view_models/startup_viewmodel.dart';
import '../ui/tasks/view_models/tasks_viewmodel.dart';
import 'router.dart';
import 'routes.dart';

/// Watched by the app for as long as it runs.
final notificationRouterProvider = Provider<NotificationRouter>((ref) {
  final router = NotificationRouter(ref);
  ref.onDispose(router.dispose);
  return router;
});

/// Opens the screen a notification is about. While the app is locked or an obligation is open, it waits; without a
/// session it is dropped, because it was meant for somebody who has left.
class NotificationRouter {
  NotificationRouter(this._ref) {
    _opened = _ref.read(pushRepositoryProvider).watchOpened().listen(open);
    _ref.listen(startupViewModelProvider, (_, _) => _openPending());
  }

  final Ref _ref;
  late final StreamSubscription<AppNotification> _opened;
  AppNotification? _pending;

  void dispose() => _opened.cancel();

  void open(AppNotification notification) {
    _pending = notification;
    _openPending();
  }

  void _openPending() {
    final notification = _pending;
    final startup = _ref.read(startupViewModelProvider).value;
    if (notification == null || startup == null) return;
    switch (startup.session) {
      case SignedOut():
        _pending = null;
      case SignedIn(requiredAction: null) when !startup.needsInitialSync && !startup.version.isUpdateRequired:
        _pending = null;
        _show(notification).ignore();
      case SignedIn() || SessionLocked():
        break;
    }
  }

  Future<void> _show(AppNotification notification) async {
    // The same change of the session also moves the router; that must be over, or it would win.
    await WidgetsBinding.instance.endOfFrame;
    final router = _ref.read(routerProvider);
    final id = notification.targetId;
    switch (notification.kind) {
      case NotificationKind.newTask || NotificationKind.taskDue:
        // The list on the phone may not have the task yet.
        _ref.read(tasksViewModelProvider.notifier).refresh().ignore();
        router.go(Routes.tasks, extra: id == null ? null : OpenTaskRequest(id));
      case NotificationKind.priceRejected:
        // It may stand for several prices and names only the first, so the list is opened.
        router.go(Routes.history, extra: OpenRejectedRequest());
      case NotificationKind.priceConflict:
        router.go(Routes.history);
        await _showConflict(router, id);
      case NotificationKind.newCodeOfConduct:
        router.go(Routes.profile);
        unawaited(router.push(Routes.codeOfConduct));
      case null:
        router.go(Routes.tasks);
    }
  }

  Future<void> _showConflict(GoRouter router, String? serverId) async {
    var target = Routes.conflicts;
    if (serverId != null) {
      try {
        final entry = await _ref.read(priceRepositoryProvider).openServerEntry(serverId);
        target = Routes.conflict(entry.localId);
      } on AppFailure {
        // Without a signal, or somebody else's: the ones this phone knows are shown.
      }
    }
    if (_ref.read(startupViewModelProvider).value?.session is SignedIn) unawaited(router.push(target));
  }
}

import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../domain/models/email_link.dart';
import '../domain/models/history.dart';
import '../domain/models/price_entry.dart';
import '../domain/models/session_state.dart';
import '../domain/models/task.dart';
import '../ui/auth/widgets/activation_screen.dart';
import '../ui/auth/widgets/forgot_password_screen.dart';
import '../ui/auth/widgets/required_password_screen.dart';
import '../ui/auth/widgets/required_two_factor_screen.dart';
import '../ui/auth/widgets/reset_password_screen.dart';
import '../ui/auth/widgets/sign_in_screen.dart';
import '../ui/auth/widgets/sign_out_sheet.dart';
import '../ui/auth/widgets/two_factor_screen.dart';
import '../ui/code_of_conduct/widgets/code_of_conduct_screen.dart';
import '../ui/code_of_conduct/widgets/code_of_conduct_sheet.dart';
import '../ui/conflict/widgets/conflict_screen.dart';
import '../ui/core/ui/floating_nav.dart';
import '../ui/core/ui/tab_scaffold.dart';
import '../ui/core/view_models/sync_status_viewmodel.dart';
import '../ui/history/widgets/history_screen.dart';
import '../ui/price_entry/widgets/price_entry_screen.dart';
import '../ui/profile/widgets/edit_profile_screen.dart';
import '../ui/profile/widgets/profile_screen.dart';
import '../ui/security/widgets/app_lock_screen.dart';
import '../ui/security/widgets/change_password_screen.dart';
import '../ui/security/widgets/devices_screen.dart';
import '../ui/security/widgets/sign_in_history_screen.dart';
import '../ui/security/widgets/two_factor_screen.dart' show TwoFactorSettingsScreen;
import '../ui/security/widgets/two_factor_setup_screen.dart';
import '../ui/security/widgets/unlock_button.dart';
import '../ui/startup/view_models/startup_viewmodel.dart';
import '../ui/startup/widgets/initial_sync_screen.dart';
import '../ui/startup/widgets/push_notices.dart';
import '../ui/startup/widgets/startup_screen.dart';
import '../ui/startup/widgets/update_offer.dart';
import '../ui/startup/widgets/update_required_screen.dart';
import '../ui/sync/widgets/sync_notices.dart';
import '../ui/sync/widgets/sync_screen.dart';
import '../ui/tasks/widgets/tasks_screen.dart';
import 'notification_router.dart';
import 'routes.dart';
import 'transitions.dart';

final routerProvider = Provider<GoRouter>((ref) {
  final refresh = ValueNotifier(0);
  // Where the officer was when the app locked, to go on from there.
  String? leftAt;
  ref.listen(startupViewModelProvider, (_, _) => refresh.value++);
  final router = GoRouter(
    initialLocation: Routes.startup,
    refreshListenable: refresh,
    redirect: (_, state) {
      final startup = ref.read(startupViewModelProvider);
      final location = state.matchedLocation;
      final target = guard(startup, location);
      switch (startup.value?.session) {
        case SessionLocked() when location != Routes.startup && !Routes.public.contains(location):
          leftAt = location;
        case SignedIn() when target == Routes.tasks:
          final place = leftAt;
          leftAt = null;
          return place ?? target;
        case SignedOut():
          leftAt = null;
        default:
          break;
      }
      return target;
    },
    // An unknown link opens the start, never an error page with the link in it.
    onException: (_, _, router) => router.go(Routes.startup),
    routes: _routes,
  );
  ref.onDispose(() {
    router.dispose();
    refresh.dispose();
  });
  return router;
});

/// Where [location] really leads: update first, then the session. Null keeps it.
String? guard(AsyncValue<StartupState> startup, String location) {
  final state = startup.value;
  String? unlessThere(String target) => location == target ? null : target;
  if (state == null) return unlessThere(Routes.startup);
  if (state.version.isUpdateRequired) return unlessThere(Routes.updateRequired);
  final isGate = const {
    Routes.startup,
    Routes.updateRequired,
    Routes.requiredPassword,
    Routes.requiredTwoFactor,
    Routes.initialSync,
  }.contains(location);
  return switch (state.session) {
    SignedOut() => Routes.public.contains(location) ? null : Routes.signIn,
    // A forgotten password and the code after it must stay reachable.
    SessionLocked() => Routes.public.contains(location) ? null : Routes.signIn,
    SignedIn(requiredAction: RequiredAction.changePassword) => unlessThere(Routes.requiredPassword),
    SignedIn(requiredAction: RequiredAction.enableTwoFactor) => unlessThere(Routes.requiredTwoFactor),
    SignedIn() when state.needsInitialSync => unlessThere(Routes.initialSync),
    SignedIn() => isGate || Routes.public.contains(location) ? Routes.tasks : null,
  };
}

GoRoute _pushed(String path, Widget screen) =>
    GoRoute(path: path, pageBuilder: (context, state) => pushPage(context, state, screen));

/// Only reached with a link that `DeepLinkRouter` has checked. Its token stays out of the address.
GoRoute _emailed(String path, Widget Function(String token) build) => GoRoute(
  path: path,
  redirect: (_, state) => state.extra is EmailLink ? null : Routes.signIn,
  builder: (_, state) => build((state.extra! as EmailLink).token),
);

final _routes = <RouteBase>[
  GoRoute(path: Routes.startup, builder: (_, _) => const StartupScreen()),
  GoRoute(path: Routes.updateRequired, builder: (_, _) => const UpdateRequiredScreen()),
  GoRoute(path: Routes.signIn, builder: (_, _) => const _SignInOrUnlock()),
  _pushed(Routes.verifyTwoFactor, const TwoFactorScreen()),
  GoRoute(
    path: Routes.forgotPassword,
    pageBuilder: (context, state) =>
        pushPage(context, state, ForgotPasswordScreen(initialEmail: state.extra as String? ?? '')),
  ),
  _emailed(Routes.resetPassword, (token) => ResetPasswordScreen(linkToken: token)),
  _emailed(Routes.activation, (token) => ActivationScreen(linkToken: token)),
  GoRoute(path: Routes.requiredPassword, builder: (_, _) => const RequiredPasswordScreen()),
  GoRoute(path: Routes.requiredTwoFactor, builder: (_, _) => const RequiredTwoFactorScreen()),
  GoRoute(path: Routes.initialSync, builder: (_, _) => const InitialSyncScreen()),
  StatefulShellRoute.indexedStack(
    builder: (_, _, shell) => UpdateOffer(
      child: SyncNotices(
        child: Consumer(
          builder: (_, ref, child) =>
              PushNotices(onOpen: ref.read(notificationRouterProvider).open, child: child!),
          child: _TabShell(shell: shell),
        ),
      ),
    ),
    branches: [
      StatefulShellBranch(
        routes: [
          GoRoute(
            path: Routes.tasks,
            builder: (_, state) => TasksScreen(request: state.extra as OpenTaskRequest?),
          ),
        ],
      ),
      StatefulShellBranch(
        routes: [
          GoRoute(
            path: Routes.priceEntry,
            builder: (_, state) => PriceEntryScreen(
              request: state.extra as PriceEntryRequest?,
              askForAcceptance: showCodeOfConductSheet,
            ),
          ),
        ],
      ),
      StatefulShellBranch(
        routes: [
          GoRoute(
            path: Routes.history,
            builder: (_, state) => HistoryScreen(request: state.extra as OpenRejectedRequest?),
          ),
        ],
      ),
      StatefulShellBranch(
        routes: [
          GoRoute(
            path: Routes.profile,
            builder: (_, _) => const ProfileScreen(onSignOut: showSignOutSheet),
          ),
        ],
      ),
    ],
  ),
  _pushed(Routes.sync, const SyncScreen()),
  _pushed(Routes.editProfile, const EditProfileScreen()),
  _pushed(Routes.changePassword, const ChangePasswordScreen()),
  _pushed(Routes.twoFactor, const TwoFactorSettingsScreen()),
  _pushed(Routes.twoFactorSetup, const TwoFactorSetupScreen()),
  _pushed(Routes.appLock, const AppLockScreen()),
  _pushed(Routes.devices, const DevicesScreen()),
  _pushed(Routes.signInHistory, const SignInHistoryScreen()),
  _pushed(Routes.codeOfConduct, const CodeOfConductScreen()),
  _pushed(Routes.conflicts, const ConflictScreen()),
  GoRoute(
    path: '${Routes.conflicts}/:id',
    pageBuilder: (context, state) =>
        pushPage(context, state, ConflictScreen(localId: state.pathParameters['id'])),
  ),
];

class _SignInOrUnlock extends ConsumerWidget {
  const _SignInOrUnlock();

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final isLocked = ref.watch(
      startupViewModelProvider.select((startup) => startup.value?.session is SessionLocked),
    );
    return SignInScreen(unlockButton: isLocked ? const UnlockButton() : null);
  }
}

class _TabShell extends ConsumerWidget {
  const _TabShell({required this.shell});

  final StatefulNavigationShell shell;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final waiting = ref.watch(syncStatusProvider.select((status) => status.queue.unsentCount));
    final isFirstTab = shell.currentIndex == 0;
    return PopScope(
      // System back returns to Tugas first, then leaves the app.
      canPop: isFirstTab,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop) shell.goBranch(0);
      },
      child: TabScaffold(
        items: [
          const NavItem(icon: LucideIcons.clipboardCheck, label: 'Tugas'),
          const NavItem(icon: LucideIcons.circlePlus, label: 'Input'),
          NavItem(icon: LucideIcons.history, label: 'Riwayat', badge: waiting),
          const NavItem(icon: LucideIcons.user, label: 'Profil'),
        ],
        selectedIndex: shell.currentIndex,
        onSelected: (index) => shell.goBranch(index, initialLocation: index == shell.currentIndex),
        child: shell,
      ),
    );
  }
}

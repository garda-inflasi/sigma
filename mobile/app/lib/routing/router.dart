import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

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
import '../ui/core/ui/gl_button.dart';
import '../ui/core/ui/tab_scaffold.dart';
import '../ui/core/ui/unfinished_screen.dart';
import '../ui/core/view_models/sync_status_viewmodel.dart';
import '../ui/price_entry/widgets/price_entry_screen.dart';
import '../ui/startup/view_models/startup_viewmodel.dart';
import '../ui/startup/widgets/initial_sync_screen.dart';
import '../ui/startup/widgets/startup_screen.dart';
import '../ui/startup/widgets/update_offer.dart';
import '../ui/startup/widgets/update_required_screen.dart';
import '../ui/sync/widgets/sync_notices.dart';
import '../ui/sync/widgets/sync_screen.dart';
import '../ui/tasks/widgets/tasks_screen.dart';
import 'routes.dart';
import 'transitions.dart';

final routerProvider = Provider<GoRouter>((ref) {
  final refresh = ValueNotifier(0);
  ref.listen(startupViewModelProvider, (_, _) => refresh.value++);
  final router = GoRouter(
    initialLocation: Routes.startup,
    refreshListenable: refresh,
    redirect: (_, state) => guard(ref.read(startupViewModelProvider), state.matchedLocation),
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
    SessionLocked() => unlessThere(Routes.signIn),
    SignedIn(requiredAction: RequiredAction.changePassword) => unlessThere(Routes.requiredPassword),
    SignedIn(requiredAction: RequiredAction.enableTwoFactor) => unlessThere(Routes.requiredTwoFactor),
    SignedIn() when state.needsInitialSync => unlessThere(Routes.initialSync),
    SignedIn() => isGate || Routes.public.contains(location) ? Routes.tasks : null,
  };
}

GoRoute _unfinished(String path, String name) => GoRoute(
  path: path,
  builder: (_, _) => UnfinishedScreen(name: name),
);

GoRoute _pushed(String path, Widget screen) =>
    GoRoute(path: path, pageBuilder: (context, state) => pushPage(context, state, screen));

StatefulShellBranch _tab(String path, String name) => StatefulShellBranch(routes: [_unfinished(path, name)]);

final _routes = <RouteBase>[
  GoRoute(path: Routes.startup, builder: (_, _) => const StartupScreen()),
  GoRoute(path: Routes.updateRequired, builder: (_, _) => const UpdateRequiredScreen()),
  GoRoute(path: Routes.signIn, builder: (_, _) => const SignInScreen()),
  _pushed(Routes.verifyTwoFactor, const TwoFactorScreen()),
  GoRoute(
    path: Routes.forgotPassword,
    pageBuilder: (context, state) =>
        pushPage(context, state, ForgotPasswordScreen(initialEmail: state.extra as String? ?? '')),
  ),
  GoRoute(
    path: Routes.resetPassword,
    builder: (_, state) => ResetPasswordScreen(linkToken: state.uri.queryParameters['token'] ?? ''),
  ),
  GoRoute(
    path: Routes.activation,
    builder: (_, state) => ActivationScreen(linkToken: state.uri.queryParameters['token'] ?? ''),
  ),
  GoRoute(path: Routes.requiredPassword, builder: (_, _) => const RequiredPasswordScreen()),
  GoRoute(path: Routes.requiredTwoFactor, builder: (_, _) => const RequiredTwoFactorScreen()),
  GoRoute(path: Routes.initialSync, builder: (_, _) => const InitialSyncScreen()),
  StatefulShellRoute.indexedStack(
    builder: (_, _, shell) => UpdateOffer(
      child: SyncNotices(child: _TabShell(shell: shell)),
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
      _tab(Routes.history, 'Riwayat'),
      // The profile itself comes later; signing out must already be possible.
      StatefulShellBranch(
        routes: [
          GoRoute(
            path: Routes.profile,
            builder: (context, _) => Center(
              child: GlButton(
                label: 'Keluar',
                isExpanded: false,
                variant: GlButtonVariant.danger,
                onPressed: () => showSignOutSheet(context),
              ),
            ),
          ),
        ],
      ),
    ],
  ),
  _pushed(Routes.sync, const SyncScreen()),
  _pushed(Routes.codeOfConduct, const CodeOfConductScreen()),
  _pushed(Routes.conflicts, const ConflictScreen()),
  GoRoute(
    path: '${Routes.conflicts}/:id',
    pageBuilder: (context, state) =>
        pushPage(context, state, ConflictScreen(localId: state.pathParameters['id'])),
  ),
];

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

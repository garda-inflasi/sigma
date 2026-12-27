import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../config/app_config.dart';
import '../data/services/device/deep_link_service.dart';
import '../domain/models/email_link.dart';
import '../domain/models/session_state.dart';
import '../ui/startup/view_models/startup_viewmodel.dart';
import 'router.dart';
import 'routes.dart';

final deepLinksProvider = Provider<Stream<Uri> Function()>((_) => const DeepLinkService().watch);
final publicHostProvider = Provider<String>((_) => AppConfig.publicHost);

/// Watched by the app for as long as it runs. Its state counts the links that were not opened because somebody is
/// signed in.
final deepLinkRouterProvider = NotifierProvider<DeepLinkRouter, int>(DeepLinkRouter.new);

/// Opens the two pages of the emails. Any other link changes nothing.
class DeepLinkRouter extends Notifier<int> {
  EmailLink? _pending;

  @override
  int build() {
    final links = ref.watch(deepLinksProvider)().listen(_open, onError: (_) {});
    ref.onDispose(links.cancel);
    ref.listen(startupViewModelProvider, (_, _) => _openPending());
    return 0;
  }

  void _open(Uri uri) {
    final link = EmailLink.parse(uri, host: ref.read(publicHostProvider));
    if (link == null) return;
    _pending = link;
    _openPending();
  }

  Future<void> _openPending() async {
    final link = _pending;
    final startup = ref.read(startupViewModelProvider).value;
    if (link == null || startup == null || startup.version.isUpdateRequired) return;
    _pending = null;
    if (startup.session is SignedIn) {
      state++;
      return;
    }
    final target = switch (link.kind) {
      EmailLinkKind.resetPassword => Routes.resetPassword,
      EmailLinkKind.activation => Routes.activation,
    };
    // The start also moves the router; that must be over, or it would win.
    await WidgetsBinding.instance.endOfFrame;
    if (ref.mounted) ref.read(routerProvider).go(target, extra: link);
  }
}

import 'package:flutter/cupertino.dart';
import 'package:flutter/foundation.dart';
import 'package:go_router/go_router.dart';

import '../ui/core/themes/app_motion.dart';

/// Page pushed over the tabs: slides 32 px from the right and fades in. iOS keeps its own transition, because only that
/// one follows the back swipe.
Page<void> pushPage(BuildContext context, GoRouterState state, Widget child) {
  if (defaultTargetPlatform == TargetPlatform.iOS) return CupertinoPage(key: state.pageKey, child: child);
  final duration = AppMotion.of(context).push;
  return CustomTransitionPage(
    key: state.pageKey,
    transitionDuration: duration,
    reverseTransitionDuration: duration,
    transitionsBuilder: (_, animation, _, child) {
      final progress = CurvedAnimation(parent: animation, curve: AppMotion.standard);
      return FadeTransition(
        opacity: progress,
        child: AnimatedBuilder(
          animation: progress,
          builder: (_, child) => Transform.translate(
            offset: Offset(AppMotion.pushDistance * (1 - progress.value), 0),
            child: child,
          ),
          child: child,
        ),
      );
    },
    child: child,
  );
}

import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/themes/app_colors.dart';
import '../../core/themes/app_motion.dart';
import '../../core/ui/brand.dart';
import '../../core/view_models/app_lock_viewmodel.dart';

/// Covers the app from the moment it is left until it is clear that it may stay open.
class AppLockGuard extends ConsumerStatefulWidget {
  const AppLockGuard({super.key, required this.isReady, required this.child});

  /// False until the stored session was read; before that there is nothing to hide.
  final bool isReady;
  final Widget child;

  @override
  ConsumerState<AppLockGuard> createState() => _AppLockGuardState();
}

class _AppLockGuardState extends ConsumerState<AppLockGuard> {
  late final AppLifecycleListener _lifecycle;
  Timer? _uncovering;
  bool _isCovered = false;
  bool _isPreviewHidden = false;

  AppLockViewModel get _viewModel => ref.read(appLockViewModelProvider.notifier);

  @override
  void initState() {
    super.initState();
    _lifecycle = AppLifecycleListener(onHide: _leave, onShow: _comeBack);
  }

  @override
  void dispose() {
    _uncovering?.cancel();
    _lifecycle.dispose();
    super.dispose();
  }

  void _leave() {
    if (!widget.isReady) return;
    _viewModel.leave();
    _uncovering?.cancel();
    setState(() => _isCovered = ref.read(appLockViewModelProvider).isActive);
  }

  void _comeBack() {
    if (!widget.isReady) return;
    final isLocked = _viewModel.comeBack();
    if (!isLocked) return setState(() => _isCovered = false);
    // The screen below slides away only now, so it stays covered until that is over.
    _uncovering = Timer(AppMotion.lockCover, () => setState(() => _isCovered = false));
  }

  @override
  Widget build(BuildContext context) {
    final isActive = widget.isReady && ref.watch(appLockViewModelProvider.select((lock) => lock.isActive));
    if (isActive != _isPreviewHidden) {
      _isPreviewHidden = isActive;
      _viewModel.hidePreview(isHidden: isActive);
    }
    return Stack(
      children: [
        widget.child,
        if (_isCovered)
          Positioned.fill(
            child: ColoredBox(
              color: context.colors.canvas,
              child: const Center(child: AppLogo(size: 56)),
            ),
          ),
      ],
    );
  }
}

import 'dart:async';

import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../themes/app_colors.dart';
import '../themes/app_dimens.dart';
import '../themes/app_motion.dart';
import '../themes/app_text_styles.dart';
import '../themes/app_tones.dart';
import 'layout.dart';
import 'pressable.dart';

enum ToastKind { dark, success, error, accent }

class GlToast extends StatelessWidget {
  const GlToast({super.key, required this.message, this.kind = ToastKind.dark, this.action, this.onAction});

  final String message;
  final ToastKind kind;

  /// Word at the end that runs [onAction]; the toast can only be tapped with one.
  final String? action;
  final VoidCallback? onAction;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final tones = context.tones;
    final (background, icon) = switch (kind) {
      ToastKind.dark => (colors.primary, LucideIcons.info),
      ToastKind.success => (tones.success.ink, LucideIcons.check),
      ToastKind.error => (tones.danger.ink, LucideIcons.circleAlert),
      ToastKind.accent => (tones.accent.ink, LucideIcons.refreshCw),
    };
    return Semantics(
      liveRegion: true,
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 13),
        decoration: BoxDecoration(
          color: background,
          borderRadius: AppDimens.radiusMedium,
          boxShadow: AppDimens.floatingShadow,
        ),
        child: Row(
          children: [
            Icon(icon, size: 18, color: colors.surface),
            const SizedBox(width: 10),
            Expanded(child: Text(message, style: context.textStyles.body.medium.colored(colors.surface))),
            if (action case final action?)
              Pressable(
                onPressed: onAction,
                child: Padding(
                  padding: const EdgeInsets.only(left: AppDimens.space3),
                  child: Text(action, style: context.textStyles.body.semiBold.colored(colors.surface)),
                ),
              ),
          ],
        ),
      ),
    );
  }
}

/// Place for toasts above every screen and sheet. A new toast replaces the one that is showing.
class ToastHost extends StatefulWidget {
  const ToastHost({super.key, required this.child});

  final Widget child;

  static ToastHostState of(BuildContext context) => context.findAncestorStateOfType<ToastHostState>()!;

  @override
  State<ToastHost> createState() => ToastHostState();
}

class ToastHostState extends State<ToastHost> with SingleTickerProviderStateMixin {
  late final AnimationController _controller;
  Timer? _timer;
  GlToast? _toast;

  @override
  void initState() {
    super.initState();
    _controller = AnimationController(vsync: this);
  }

  void show(String message, {ToastKind kind = ToastKind.dark, String? action, VoidCallback? onAction}) {
    final motion = AppMotion.of(context);
    _timer?.cancel();
    setState(
      () => _toast = GlToast(
        key: UniqueKey(),
        message: message,
        kind: kind,
        action: action,
        onAction: () {
          _hide();
          onAction?.call();
        },
      ),
    );
    _controller
      ..duration = motion.toastEnter
      ..reverseDuration = motion.toastExit
      ..forward(from: 0);
    _timer = Timer(AppMotion.toastVisible, _hide);
  }

  Future<void> _hide() async {
    _timer?.cancel();
    await _controller.reverse();
    if (mounted && !(_timer?.isActive ?? false)) setState(() => _toast = null);
  }

  @override
  void dispose() {
    _timer?.cancel();
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Stack(
    children: [
      widget.child,
      if (_toast case final toast?)
        Positioned(
          top: MediaQuery.viewPaddingOf(context).top + AppDimens.space2,
          left: AppDimens.screenPadding,
          right: AppDimens.screenPadding,
          child: IgnorePointer(
            ignoring: toast.action == null,
            child: AnimatedBuilder(
              animation: _controller,
              builder: (_, child) {
                final value = AppMotion.pop.transform(_controller.value);
                return Opacity(
                  opacity: _controller.value,
                  child: Transform.translate(
                    offset: Offset(0, -18 * (1 - value)),
                    child: Transform.scale(scale: 0.96 + 0.04 * value, child: child),
                  ),
                );
              },
              child: ContentWidth(
                child: Material(type: MaterialType.transparency, child: toast),
              ),
            ),
          ),
        ),
    ],
  );
}

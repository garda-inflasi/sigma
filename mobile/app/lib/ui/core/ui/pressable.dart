import 'package:flutter/material.dart';

import '../themes/app_dimens.dart';
import '../themes/app_motion.dart';

/// Anything that can be tapped: shrinks while pressed and is at least 48 dp to touch, however small it looks.
class Pressable extends StatefulWidget {
  const Pressable({
    super.key,
    required this.onPressed,
    required this.child,
    this.onLongPress,
    this.semanticLabel,
    this.isSelected,
    this.isEnabled = true,
    this.isButton = true,
    this.minTouchWidth = AppDimens.minTouchTarget,
    this.minTouchHeight = AppDimens.minTouchTarget,
  });

  final VoidCallback? onPressed;
  final VoidCallback? onLongPress;

  /// Replaces what the screen reader would read from [child].
  final String? semanticLabel;
  final bool? isSelected;

  /// Announced only; a disabled button may still answer a tap with the reason.
  final bool isEnabled;
  final bool isButton;
  final double minTouchWidth;
  final double minTouchHeight;
  final Widget child;

  @override
  State<Pressable> createState() => _PressableState();
}

class _PressableState extends State<Pressable> {
  bool _isPressed = false;

  void _setPressed(bool value) {
    if (_isPressed != value) setState(() => _isPressed = value);
  }

  @override
  Widget build(BuildContext context) {
    final onPressed = widget.onPressed;
    return MergeSemantics(
      child: Semantics(
        button: widget.isButton,
        enabled: widget.isEnabled && onPressed != null,
        selected: widget.isSelected,
        label: widget.semanticLabel,
        child: FocusableActionDetector(
          enabled: onPressed != null,
          mouseCursor: onPressed == null ? MouseCursor.defer : SystemMouseCursors.click,
          actions: {
            ActivateIntent: CallbackAction<ActivateIntent>(
              onInvoke: (_) {
                onPressed?.call();
                return null;
              },
            ),
          },
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: onPressed,
            onLongPress: widget.onLongPress,
            onTapDown: onPressed == null ? null : (_) => _setPressed(true),
            onTapUp: (_) => _setPressed(false),
            onTapCancel: () => _setPressed(false),
            child: ConstrainedBox(
              constraints: BoxConstraints(minWidth: widget.minTouchWidth, minHeight: widget.minTouchHeight),
              child: Center(
                widthFactor: 1,
                heightFactor: 1,
                child: AnimatedScale(
                  scale: _isPressed ? AppMotion.pressedScale : 1,
                  duration: AppMotion.of(context).press,
                  curve: AppMotion.standard,
                  child: ExcludeSemantics(excluding: widget.semanticLabel != null, child: widget.child),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

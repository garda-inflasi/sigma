import 'package:flutter/physics.dart';
import 'package:flutter/widgets.dart';

import '../themes/app_motion.dart';

/// Follows [position] with a spring: the active pill of the nav and of segments.
class SpringPosition extends StatefulWidget {
  const SpringPosition({super.key, required this.position, required this.builder, this.child});

  final double position;
  final Widget Function(double position, Widget? child) builder;
  final Widget? child;

  @override
  State<SpringPosition> createState() => _SpringPositionState();
}

class _SpringPositionState extends State<SpringPosition> with SingleTickerProviderStateMixin {
  late final AnimationController _controller;

  @override
  void initState() {
    super.initState();
    _controller = AnimationController.unbounded(vsync: this, value: widget.position);
  }

  @override
  void didUpdateWidget(SpringPosition oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.position == oldWidget.position) return;
    if (AppMotion.of(context).isEnabled) {
      _controller.animateWith(
        SpringSimulation(AppMotion.spring, _controller.value, widget.position, _controller.velocity),
      );
    } else {
      _controller.value = widget.position;
    }
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AnimatedBuilder(
    animation: _controller,
    builder: (_, child) => widget.builder(_controller.value, child),
    child: widget.child,
  );
}

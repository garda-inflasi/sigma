import 'dart:math';

import 'package:flutter/material.dart';

import '../themes/app_colors.dart';
import '../themes/app_motion.dart';

/// Rises and fades in once. [index] delays it after the rows before it.
class RiseIn extends StatefulWidget {
  const RiseIn({super.key, this.index = 0, required this.child});

  final int index;
  final Widget child;

  @override
  State<RiseIn> createState() => _RiseInState();
}

class _RiseInState extends State<RiseIn> with SingleTickerProviderStateMixin {
  late final AnimationController _controller;
  Animation<double>? _progress;

  @override
  void initState() {
    super.initState();
    _controller = AnimationController(vsync: this);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_progress != null) return;
    final motion = AppMotion.of(context);
    final delay = motion.stagger(widget.index);
    final total = delay + motion.rise;
    final start = total == Duration.zero ? 0.0 : delay.inMicroseconds / total.inMicroseconds;
    _progress = CurvedAnimation(
      parent: _controller,
      curve: Interval(start, 1, curve: AppMotion.standard),
    );
    _controller
      ..duration = total
      ..forward();
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AnimatedBuilder(
    animation: _controller,
    builder: (_, child) => Opacity(
      opacity: _progress!.value,
      child: Transform.translate(
        offset: Offset(0, AppMotion.riseDistance * (1 - _progress!.value)),
        child: child,
      ),
    ),
    child: widget.child,
  );
}

/// Grows in with a small overshoot: badges, ticks, thumbnails.
class PopIn extends StatelessWidget {
  const PopIn({super.key, required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) => TweenAnimationBuilder<double>(
    tween: Tween(begin: 0, end: 1),
    duration: AppMotion.of(context).popIn,
    curve: AppMotion.pop,
    builder: (_, value, child) => Opacity(
      opacity: value.clamp(0, 1),
      child: Transform.scale(scale: 0.6 + 0.4 * value, child: child),
    ),
    child: child,
  );
}

/// Shakes [child] each time [count] grows. Zero never shakes.
class Shake extends StatelessWidget {
  const Shake({super.key, required this.count, required this.child});

  final int count;
  final Widget child;

  @override
  Widget build(BuildContext context) => TweenAnimationBuilder<double>(
    key: ValueKey(count),
    tween: Tween(begin: 0, end: count == 0 ? 0 : 1),
    duration: AppMotion.of(context).shake,
    builder: (_, value, child) =>
        Transform.translate(offset: Offset(-sin(value * 4 * pi) * AppMotion.shakeDistance, 0), child: child),
    child: child,
  );
}

/// Runs only while [isActive], visible, and motion is allowed.
class _Repeating extends StatefulWidget {
  const _Repeating({required this.period, required this.isActive, required this.builder});

  final Duration period;
  final bool isActive;
  final Widget Function(Animation<double>? animation) builder;

  @override
  State<_Repeating> createState() => _RepeatingState();
}

class _RepeatingState extends State<_Repeating> with SingleTickerProviderStateMixin {
  late final AnimationController _controller;

  @override
  void initState() {
    super.initState();
    _controller = AnimationController(vsync: this, duration: widget.period);
  }

  bool get _isRunning => widget.isActive && AppMotion.of(context).isEnabled;

  void _update() {
    if (_isRunning && !_controller.isAnimating) {
      _controller.repeat();
    } else if (!_isRunning && _controller.isAnimating) {
      _controller.reset();
    }
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _update();
  }

  @override
  void didUpdateWidget(_Repeating oldWidget) {
    super.didUpdateWidget(oldWidget);
    _update();
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) =>
      RepaintBoundary(child: widget.builder(_isRunning ? _controller : null));
}

/// Turns [child] while [isActive].
class Spin extends StatelessWidget {
  const Spin({super.key, this.isActive = true, required this.child});

  final bool isActive;
  final Widget child;

  @override
  Widget build(BuildContext context) => _Repeating(
    period: AppMotion.spin,
    isActive: isActive,
    builder: (turns) => turns == null ? child : RotationTransition(turns: turns, child: child),
  );
}

/// Round dot; while [isLive] a ring grows from it and fades.
class LiveDot extends StatelessWidget {
  const LiveDot({super.key, required this.color, this.size = 6, this.isLive = false});

  final Color color;
  final double size;
  final bool isLive;

  @override
  Widget build(BuildContext context) => _Repeating(
    period: AppMotion.pulse,
    isActive: isLive,
    builder: (progress) => CustomPaint(size: Size.square(size), painter: _LiveDotPainter(color, progress)),
  );
}

class _LiveDotPainter extends CustomPainter {
  _LiveDotPainter(this.color, this.progress) : super(repaint: progress);

  final Color color;
  final Animation<double>? progress;

  @override
  void paint(Canvas canvas, Size size) {
    final center = size.center(Offset.zero);
    final progress = this.progress;
    if (progress != null) {
      final eased = Curves.easeOut.transform(progress.value);
      canvas.drawCircle(
        center,
        size.width / 2 + AppMotion.pulseRadius * eased,
        Paint()..color = color.withValues(alpha: 0.45 * (1 - eased)),
      );
    }
    canvas.drawCircle(center, size.width / 2, Paint()..color = color);
  }

  @override
  bool shouldRepaint(_LiveDotPainter oldDelegate) =>
      color != oldDelegate.color || progress != oldDelegate.progress;
}

/// Text cursor of the price and code boxes.
class Caret extends StatelessWidget {
  const Caret({super.key, required this.height});

  final double height;

  @override
  Widget build(BuildContext context) {
    final bar = SizedBox(
      width: 2,
      height: height,
      child: ColoredBox(color: context.colors.accent),
    );
    return _Repeating(
      period: AppMotion.caret,
      isActive: true,
      builder: (progress) => progress == null
          ? bar
          : AnimatedBuilder(
              animation: progress,
              builder: (_, child) => Opacity(opacity: progress.value < 0.5 ? 1 : 0, child: child),
              child: bar,
            ),
    );
  }
}

/// Placeholder in the shape of the card it stands for.
class Shimmer extends StatelessWidget {
  const Shimmer({super.key, required this.height, this.width, required this.borderRadius});

  final double height;
  final double? width;
  final BorderRadius borderRadius;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    return ExcludeSemantics(
      child: SizedBox(
        height: height,
        width: width,
        child: _Repeating(
          period: AppMotion.shimmer,
          isActive: true,
          builder: (progress) => progress == null
              ? DecoratedBox(
                  decoration: BoxDecoration(color: colors.track, borderRadius: borderRadius),
                )
              : AnimatedBuilder(
                  animation: progress,
                  builder: (_, _) => DecoratedBox(
                    decoration: BoxDecoration(
                      borderRadius: borderRadius,
                      gradient: LinearGradient(
                        begin: Alignment(-3 + 4 * progress.value, 0),
                        end: Alignment(-1 + 4 * progress.value, 0),
                        colors: [colors.track, colors.surface, colors.track],
                      ),
                    ),
                  ),
                ),
        ),
      ),
    );
  }
}

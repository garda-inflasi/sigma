import 'package:flutter/material.dart';

import '../themes/app_dimens.dart';
import '../themes/app_motion.dart';
import 'floating_nav.dart';
import 'layout.dart';

/// Tab content under the floating nav. The content rises when the tab changes and keeps its state.
class TabScaffold extends StatefulWidget {
  const TabScaffold({
    super.key,
    required this.items,
    required this.selectedIndex,
    required this.onSelected,
    required this.child,
  });

  final List<NavItem> items;
  final int selectedIndex;
  final ValueChanged<int> onSelected;
  final Widget child;

  @override
  State<TabScaffold> createState() => _TabScaffoldState();
}

class _TabScaffoldState extends State<TabScaffold> with SingleTickerProviderStateMixin {
  late final AnimationController _controller;
  late final CurvedAnimation _progress;

  @override
  void initState() {
    super.initState();
    _controller = AnimationController(vsync: this, value: 1);
    _progress = CurvedAnimation(parent: _controller, curve: AppMotion.standard);
  }

  @override
  void didUpdateWidget(TabScaffold oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.selectedIndex == oldWidget.selectedIndex) return;
    _controller
      ..duration = AppMotion.of(context).tab
      ..forward(from: 0);
  }

  @override
  void dispose() {
    _progress.dispose();
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    // The nav stays behind the keyboard instead of riding on it.
    resizeToAvoidBottomInset: false,
    body: Stack(
      children: [
        Positioned.fill(
          child: FadeTransition(
            opacity: _progress,
            child: AnimatedBuilder(
              animation: _progress,
              builder: (_, child) => Transform.translate(
                offset: Offset(0, AppMotion.riseDistance * (1 - _progress.value)),
                child: child,
              ),
              child: widget.child,
            ),
          ),
        ),
        Positioned(
          left: AppDimens.screenPadding,
          right: AppDimens.screenPadding,
          bottom: navBottomOffset(context),
          child: FloatingNav(
            items: widget.items,
            selectedIndex: widget.selectedIndex,
            onSelected: widget.onSelected,
          ),
        ),
      ],
    ),
  );
}

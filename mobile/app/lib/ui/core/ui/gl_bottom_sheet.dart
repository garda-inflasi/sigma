import 'package:flutter/material.dart';

import '../themes/app_colors.dart';
import '../themes/app_dimens.dart';
import '../themes/app_motion.dart';

/// Opens [builder], usually a [GlBottomSheet], over the whole app. System back, the scrim and the handle close it.
Future<T?> showGlBottomSheet<T>(
  BuildContext context, {
  required String label,
  required WidgetBuilder builder,
}) => Navigator.of(context, rootNavigator: true).push(
  _SheetRoute<T>(label: label, builder: builder, motion: AppMotion.of(context), scrim: context.colors.scrim),
);

class _SheetRoute<T> extends PopupRoute<T> {
  _SheetRoute({required this.label, required this.builder, required this.motion, required this.scrim});

  final String label;
  final WidgetBuilder builder;
  final AppMotion motion;
  final Color scrim;

  @override
  Color get barrierColor => scrim;
  @override
  bool get barrierDismissible => true;
  @override
  String get barrierLabel => 'Tutup';
  @override
  Curve get barrierCurve => Curves.easeOut;
  @override
  Duration get transitionDuration => motion.sheetEnter;
  @override
  Duration get reverseTransitionDuration => motion.sheetExit;

  @override
  Widget buildPage(BuildContext context, Animation<double> animation, Animation<double> _) => Semantics(
    scopesRoute: true,
    namesRoute: true,
    explicitChildNodes: true,
    label: label,
    child: Align(
      alignment: Alignment.bottomCenter,
      child: Builder(builder: builder),
    ),
  );

  @override
  Widget buildTransitions(
    BuildContext context,
    Animation<double> animation,
    Animation<double> _,
    Widget child,
  ) => AnimatedBuilder(
    animation: animation,
    builder: (_, child) {
      final isLeaving = animation.status == AnimationStatus.reverse;
      final hidden = isLeaving
          ? AppMotion.exit.transform(1 - animation.value) * 1.05
          : 1 - AppMotion.standard.transform(animation.value);
      return FractionalTranslation(translation: Offset(0, hidden), child: child);
    },
    child: child,
  );
}

/// White sheet: handle, content that scrolls only when it must, and a [footer] that always stays in view.
class GlBottomSheet extends StatefulWidget {
  const GlBottomSheet({super.key, required this.children, this.pinned = const [], this.footer = const []});

  /// Stays above the scrolling part.
  final List<Widget> pinned;
  final List<Widget> children;
  final List<Widget> footer;

  @override
  State<GlBottomSheet> createState() => _GlBottomSheetState();
}

class _GlBottomSheetState extends State<GlBottomSheet> {
  static const _handleHeight = 26.0;
  static const _closeDistance = 80.0;
  static const _closeVelocity = 600.0;

  double _dragged = 0;

  void _endDrag(DragEndDetails details) {
    if (_dragged > _closeDistance || (details.primaryVelocity ?? 0) > _closeVelocity) {
      Navigator.pop(context);
    } else {
      setState(() => _dragged = 0);
    }
  }

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final media = MediaQuery.of(context);
    const side = EdgeInsets.symmetric(horizontal: AppDimens.sheetPadding);
    const gap = SizedBox(height: AppDimens.cardGap);
    List<Widget> spaced(List<Widget> widgets) => [
      for (final (index, widget) in widgets.indexed) ...[if (index > 0) gap, widget],
    ];
    return Padding(
      padding: EdgeInsets.only(bottom: media.viewInsets.bottom),
      child: Transform.translate(
        offset: Offset(0, _dragged),
        child: ConstrainedBox(
          constraints: BoxConstraints(
            maxWidth: AppDimens.maxContentWidth,
            maxHeight: (media.size.height - media.viewInsets.bottom) * 0.9,
          ),
          child: Material(
            color: colors.surface,
            borderRadius: AppDimens.radiusSheet,
            clipBehavior: Clip.antiAlias,
            child: Stack(
              children: [
                Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    const SizedBox(height: _handleHeight + 2),
                    for (final widget in widget.pinned) ...[Padding(padding: side, child: widget), gap],
                    Flexible(
                      child: SingleChildScrollView(
                        padding: side,
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.stretch,
                          children: spaced(widget.children),
                        ),
                      ),
                    ),
                    for (final widget in widget.footer) ...[gap, Padding(padding: side, child: widget)],
                    SizedBox(height: 28 + (media.viewInsets.bottom > 0 ? 0 : media.viewPadding.bottom)),
                  ],
                ),
                Align(
                  alignment: Alignment.topCenter,
                  heightFactor: 1,
                  child: _Handle(
                    onDrag: (delta) =>
                        setState(() => _dragged = (_dragged + delta).clamp(0, double.infinity)),
                    onDragEnd: _endDrag,
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class _Handle extends StatelessWidget {
  const _Handle({required this.onDrag, required this.onDragEnd});

  final ValueChanged<double> onDrag;
  final GestureDragEndCallback onDragEnd;

  @override
  Widget build(BuildContext context) => Semantics(
    button: true,
    label: 'Tutup lembar',
    child: GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: () => Navigator.pop(context),
      onVerticalDragUpdate: (details) => onDrag(details.delta.dy),
      onVerticalDragEnd: onDragEnd,
      child: SizedBox(
        width: 72,
        height: AppDimens.minTouchTarget,
        child: Align(alignment: const Alignment(0, -0.52), child: const HandleBar(width: 40, height: 5)),
      ),
    ),
  );
}

class HandleBar extends StatelessWidget {
  const HandleBar({super.key, required this.width, required this.height});

  final double width;
  final double height;

  @override
  Widget build(BuildContext context) => Container(
    width: width,
    height: height,
    decoration: BoxDecoration(color: context.colors.fieldBorder, borderRadius: AppDimens.radiusFull),
  );
}

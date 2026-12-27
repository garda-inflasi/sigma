import 'dart:async';

import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../themes/app_colors.dart';
import '../themes/app_dimens.dart';
import '../themes/app_motion.dart';
import '../themes/app_text_styles.dart';
import '../themes/app_tones.dart';
import 'gl_button.dart';
import 'layout.dart';
import 'motion.dart';

/// Nothing to show, and why.
class EmptyState extends StatelessWidget {
  const EmptyState({
    super.key,
    required this.title,
    this.description,
    this.icon,
    this.isDone = false,
    this.action,
  });

  final String title;
  final String? description;
  final IconData? icon;

  /// Empty because everything is finished: green.
  final bool isDone;
  final Widget? action;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final tone = isDone ? context.tones.success : context.tones.neutral;
    return DashedBorder(
      color: isDone ? tone.border : colors.fieldBorder,
      borderRadius: AppDimens.radiusCard,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: AppDimens.space4, vertical: 32),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          spacing: AppDimens.space2,
          children: [
            const SizedBox(width: double.infinity),
            if (icon != null)
              PopIn(
                child: Container(
                  width: 44,
                  height: 44,
                  decoration: BoxDecoration(color: tone.soft, shape: BoxShape.circle),
                  child: Icon(icon, size: 22, color: tone.ink),
                ),
              ),
            Text(
              title,
              textAlign: TextAlign.center,
              style: context.textStyles.body.medium.colored(isDone ? tone.ink : colors.textMedium),
            ),
            if (description != null)
              Text(
                description!,
                textAlign: TextAlign.center,
                style: context.textStyles.caption.colored(colors.textMedium),
              ),
            ?action,
          ],
        ),
      ),
    );
  }
}

/// Failure without cached data to show instead.
class ErrorCard extends StatelessWidget {
  const ErrorCard({super.key, required this.message, this.requestId, this.onRetry});

  final String message;

  /// For support.
  final String? requestId;
  final VoidCallback? onRetry;

  @override
  Widget build(BuildContext context) => Semantics(
    liveRegion: true,
    child: GlCard(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: AppDimens.space3,
        children: [
          Icon(LucideIcons.circleAlert, size: 26, color: context.tones.danger.ink),
          Text(message, textAlign: TextAlign.center, style: context.textStyles.body),
          if (requestId != null)
            Text('ID $requestId', textAlign: TextAlign.center, style: context.textStyles.code.sized(11)),
          if (onRetry != null)
            GlButton(
              label: 'Coba lagi',
              onPressed: onRetry,
              variant: GlButtonVariant.secondary,
              size: GlButtonSize.medium,
            ),
        ],
      ),
    ),
  );
}

/// Loading outline in the shape of the cards. Shows after a short wait, so fast answers do not flash.
class LoadingCards extends StatefulWidget {
  const LoadingCards({super.key, this.count = 3, this.height = 120});

  final int count;
  final double height;

  @override
  State<LoadingCards> createState() => _LoadingCardsState();
}

class _LoadingCardsState extends State<LoadingCards> {
  late final Timer _timer;
  bool _isVisible = false;

  @override
  void initState() {
    super.initState();
    _timer = Timer(AppMotion.shimmerDelay, () => setState(() => _isVisible = true));
  }

  @override
  void dispose() {
    _timer.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Semantics(
    label: 'Memuat',
    child: Column(
      spacing: AppDimens.cardGap,
      children: [
        for (var index = 0; index < widget.count; index++)
          _isVisible
              ? Shimmer(height: widget.height, width: double.infinity, borderRadius: AppDimens.radiusCard)
              : SizedBox(height: widget.height),
      ],
    ),
  );
}

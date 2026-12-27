import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../themes/app_dimens.dart';
import '../themes/app_text_styles.dart';
import 'gl_button.dart';
import 'layout.dart';

/// Page pushed over the tabs: back button, title, and content that scrolls.
class PushedPage extends StatelessWidget {
  const PushedPage({
    super.key,
    required this.title,
    required this.children,
    this.trailing,
    this.footer,
    this.hasBack = true,
  });

  final String title;
  final Widget? trailing;
  final List<Widget> children;

  /// Stays at the bottom, above the keyboard.
  final Widget? footer;
  final bool hasBack;

  @override
  Widget build(BuildContext context) => Scaffold(
    body: SafeArea(
      child: ContentWidth(
        child: Column(
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(
                AppDimens.screenPadding - 2,
                AppDimens.space2 - 2,
                AppDimens.screenPadding,
                0,
              ),
              child: Row(
                children: [
                  if (hasBack)
                    GlIconButton(
                      icon: LucideIcons.chevronLeft,
                      semanticLabel: 'Kembali',
                      onPressed: () => Navigator.maybePop(context),
                    )
                  else
                    const SizedBox(height: AppDimens.minTouchTarget, width: 2),
                  const SizedBox(width: 8),
                  Expanded(
                    child: Semantics(header: true, child: Text(title, style: context.textStyles.pageTitle)),
                  ),
                  ?trailing,
                ],
              ),
            ),
            Expanded(
              child: ListView(
                padding: const EdgeInsets.fromLTRB(
                  AppDimens.screenPadding,
                  AppDimens.space3,
                  AppDimens.screenPadding,
                  AppDimens.space6,
                ),
                children: [
                  for (final (index, child) in children.indexed) ...[
                    if (index > 0) const SizedBox(height: AppDimens.cardGap),
                    child,
                  ],
                ],
              ),
            ),
            if (footer != null)
              Padding(
                padding: const EdgeInsets.fromLTRB(
                  AppDimens.screenPadding,
                  AppDimens.space2,
                  AppDimens.screenPadding,
                  AppDimens.space4,
                ),
                child: footer,
              ),
          ],
        ),
      ),
    ),
  );
}

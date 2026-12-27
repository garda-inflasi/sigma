import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../../core/themes/app_colors.dart';
import '../../core/themes/app_dimens.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/themes/app_tones.dart';
import '../../core/ui/gl_button.dart';
import '../../core/ui/layout.dart';
import '../../core/ui/motion.dart';
import '../../core/ui/private_screen.dart';

/// Layout of the pages around signing in: icon, title, content, and a footer that rides on the keyboard.
class AuthPage extends StatelessWidget {
  const AuthPage({
    super.key,
    required this.icon,
    required this.title,
    required this.message,
    required this.children,
    this.footer = const [],
    this.hasBack = true,
  });

  final IconData icon;
  final String title;
  final String message;
  final List<Widget> children;
  final List<Widget> footer;
  final bool hasBack;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final tone = context.tones.accent;
    return PrivateScreen(
      child: Scaffold(
        body: SafeArea(
          child: ContentWidth(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Expanded(
                  child: ListView(
                    padding: const EdgeInsets.fromLTRB(
                      AppDimens.signInPadding,
                      AppDimens.space2,
                      AppDimens.signInPadding,
                      AppDimens.space4,
                    ),
                    children: [
                      if (hasBack)
                        Align(
                          alignment: Alignment.centerLeft,
                          child: GlIconButton(
                            icon: LucideIcons.chevronLeft,
                            semanticLabel: 'Kembali',
                            onPressed: () => Navigator.maybePop(context),
                          ),
                        ),
                      const SizedBox(height: AppDimens.space5),
                      Align(
                        alignment: Alignment.centerLeft,
                        child: PopIn(
                          child: Container(
                            width: 64,
                            height: 64,
                            decoration: BoxDecoration(color: tone.soft, borderRadius: AppDimens.radiusCard),
                            child: Icon(icon, size: 30, color: colors.accent),
                          ),
                        ),
                      ),
                      const SizedBox(height: AppDimens.space5),
                      RiseIn(
                        index: 1,
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          spacing: 6,
                          children: [
                            Semantics(
                              header: true,
                              child: Text(title, style: context.textStyles.screenTitle.sized(26)),
                            ),
                            Text(message, style: context.textStyles.body.colored(colors.textMedium)),
                          ],
                        ),
                      ),
                      const SizedBox(height: AppDimens.space5),
                      for (final (index, child) in children.indexed) ...[
                        if (index > 0) const SizedBox(height: AppDimens.cardGap),
                        child,
                      ],
                    ],
                  ),
                ),
                if (footer.isNotEmpty)
                  Padding(
                    padding: const EdgeInsets.fromLTRB(
                      AppDimens.signInPadding,
                      AppDimens.space2,
                      AppDimens.signInPadding,
                      AppDimens.space4,
                    ),
                    child: Column(spacing: AppDimens.space2, children: footer),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

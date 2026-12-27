import 'package:flutter/material.dart';

import '../themes/app_colors.dart';
import '../themes/app_text_styles.dart';
import 'pressable.dart';

/// Teal words that act as a button.
class TextLink extends StatelessWidget {
  const TextLink({super.key, required this.label, required this.onPressed});

  final String label;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) => Pressable(
    onPressed: onPressed,
    child: Text(label, style: context.textStyles.body.semiBold.sized(13).colored(context.colors.accentInk)),
  );
}

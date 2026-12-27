import 'package:flutter/material.dart';

import '../../core/themes/app_colors.dart';
import '../../core/themes/app_dimens.dart';
import '../../core/themes/app_text_styles.dart';

class InitialsAvatar extends StatelessWidget {
  const InitialsAvatar(this.initials, {super.key, required this.size});

  final String initials;
  final double size;

  @override
  Widget build(BuildContext context) => ExcludeSemantics(
    child: Container(
      width: size,
      height: size,
      alignment: Alignment.center,
      decoration: BoxDecoration(
        color: context.colors.avatar,
        borderRadius: size > 60 ? AppDimens.radiusAvatar : AppDimens.radiusList,
      ),
      child: Text(
        initials,
        textScaler: TextScaler.noScaling,
        style: context.textStyles.cardTitle.sized(size * 0.36).colored(context.colors.accentOnPrimary),
      ),
    ),
  );
}

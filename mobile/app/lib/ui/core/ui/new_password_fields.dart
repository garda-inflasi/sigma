import 'package:flutter/material.dart';

import '../../../domain/models/password_rules.dart';
import '../themes/app_dimens.dart';
import 'gl_text_field.dart';
import 'password_meter.dart';

/// Two fields for a new password with the meter and the rules, ticked while typing.
class NewPasswordFields extends StatefulWidget {
  const NewPasswordFields({super.key, required this.onChanged, this.onSubmitted});

  final ValueChanged<PasswordRules> onChanged;
  final VoidCallback? onSubmitted;

  @override
  State<NewPasswordFields> createState() => _NewPasswordFieldsState();
}

class _NewPasswordFieldsState extends State<NewPasswordFields> {
  final _password = TextEditingController();
  final _confirmation = TextEditingController();

  PasswordRules get _rules => PasswordRules(_password.text, _confirmation.text);

  @override
  void dispose() {
    _password.dispose();
    _confirmation.dispose();
    super.dispose();
  }

  void _update(String _) {
    setState(() {});
    widget.onChanged(_rules);
  }

  @override
  Widget build(BuildContext context) {
    final rules = _rules;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: AppDimens.cardGap,
      children: [
        GlTextField(
          label: 'Kata sandi baru',
          controller: _password,
          isPassword: true,
          maxLength: PasswordRules.maxLength,
          autofillHints: const [AutofillHints.newPassword],
          textInputAction: TextInputAction.next,
          onChanged: _update,
        ),
        PasswordMeter(score: rules.score),
        GlTextField(
          label: 'Ulangi kata sandi baru',
          controller: _confirmation,
          isPassword: true,
          maxLength: PasswordRules.maxLength,
          autofillHints: const [AutofillHints.newPassword],
          textInputAction: TextInputAction.done,
          onChanged: _update,
          onSubmitted: (_) => widget.onSubmitted?.call(),
        ),
        Column(
          spacing: AppDimens.space2,
          children: [
            RequirementRow(label: 'Minimal 12 karakter', isMet: rules.isLongEnough),
            RequirementRow(label: 'Huruf besar dan huruf kecil', isMet: rules.hasBothCases),
            RequirementRow(label: 'Mengandung angka', isMet: rules.hasDigit),
            RequirementRow(label: 'Kedua isian kata sandi baru sama', isMet: rules.isConfirmed),
          ],
        ),
      ],
    );
  }
}

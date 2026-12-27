import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/themes/app_colors.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/ui/gl_bottom_sheet.dart';
import '../../core/ui/gl_button.dart';
import '../../core/ui/gl_text_field.dart';
import '../../core/ui/motion.dart';
import '../view_models/two_factor_viewmodel.dart';

/// Asks for the password before a change to two-factor. [submit] gives null when it was refused; the sheet then stays.
Future<T?> showPasswordSheet<T>(
  BuildContext context, {
  required String title,
  required String message,
  required String action,
  bool isDanger = false,
  required Future<T?> Function(TwoFactorViewModel viewModel, String password) submit,
}) => showGlBottomSheet<T>(
  context,
  label: title,
  builder: (_) =>
      PasswordSheet<T>(title: title, message: message, action: action, isDanger: isDanger, submit: submit),
);

class PasswordSheet<T> extends ConsumerStatefulWidget {
  const PasswordSheet({
    super.key,
    required this.title,
    required this.message,
    required this.action,
    required this.isDanger,
    required this.submit,
  });

  final String title;
  final String message;
  final String action;
  final bool isDanger;
  final Future<T?> Function(TwoFactorViewModel viewModel, String password) submit;

  @override
  ConsumerState<PasswordSheet<T>> createState() => _PasswordSheetState<T>();
}

class _PasswordSheetState<T> extends ConsumerState<PasswordSheet<T>> {
  final _password = TextEditingController();

  @override
  void dispose() {
    _password.dispose();
    super.dispose();
  }

  Future<void> _submit() async {
    if (_password.text.isEmpty) return;
    final result = await widget.submit(ref.read(twoFactorViewModelProvider.notifier), _password.text);
    if (!mounted) return;
    if (result == null) return setState(_password.clear);
    Navigator.pop(context, result);
  }

  @override
  Widget build(BuildContext context) {
    final status = ref.watch(twoFactorViewModelProvider);
    return GlBottomSheet(
      footer: [
        GlButton(
          label: widget.action,
          variant: widget.isDanger ? GlButtonVariant.danger : GlButtonVariant.primary,
          isBusy: status.isBusy,
          isEnabled: _password.text.isNotEmpty && !status.isWaiting,
          onPressed: _submit,
        ),
        GlButton(
          label: 'Batal',
          variant: GlButtonVariant.text,
          size: GlButtonSize.small,
          onPressed: () => Navigator.pop(context),
        ),
      ],
      children: [
        Semantics(header: true, child: Text(widget.title, style: context.textStyles.sheetTitle)),
        Text(widget.message, style: context.textStyles.body.colored(context.colors.textMedium)),
        Shake(
          count: status.errorCount,
          child: GlTextField(
            label: 'Kata sandi',
            controller: _password,
            isPassword: true,
            error: status.message,
            autofillHints: const [AutofillHints.password],
            textInputAction: TextInputAction.done,
            onChanged: (_) {
              ref.read(twoFactorViewModelProvider.notifier).clearError();
              setState(() {});
            },
            onSubmitted: (_) => _submit(),
          ),
        ),
      ],
    );
  }
}

import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../../../domain/models/password_rules.dart';
import '../../../routing/routes.dart';
import '../../core/ui/gl_button.dart';
import '../../core/ui/gl_text_field.dart';
import '../../core/ui/gl_toast.dart';
import '../../core/ui/motion.dart';
import '../../core/ui/new_password_fields.dart';
import '../view_models/reset_password_viewmodel.dart';
import 'auth_page.dart';

/// Opened by the link in an email, which carries [linkToken].
class ResetPasswordScreen extends ConsumerStatefulWidget {
  const ResetPasswordScreen({super.key, required this.linkToken});

  final String linkToken;

  @override
  ConsumerState<ResetPasswordScreen> createState() => _ResetPasswordScreenState();
}

class _ResetPasswordScreenState extends ConsumerState<ResetPasswordScreen> {
  PasswordRules _password = const PasswordRules('', '');

  Future<void> _save() async {
    final toasts = ToastHost.of(context);
    final viewModel = ref.read(resetPasswordViewModelProvider.notifier);
    if (!await viewModel.save(widget.linkToken, _password)) return;
    toasts.show('Kata sandi diperbarui. Silakan masuk.', kind: ToastKind.success);
    if (mounted) context.go(Routes.signIn);
  }

  @override
  Widget build(BuildContext context) {
    final status = ref.watch(resetPasswordViewModelProvider);
    return AuthPage(
      icon: LucideIcons.keyRound,
      title: 'Atur ulang kata sandi',
      message: 'Buat kata sandi baru. Semua perangkat perlu masuk lagi.',
      hasBack: false,
      footer: [
        GlButton(
          label: 'Simpan kata sandi',
          isBusy: status.isBusy,
          isEnabled: _password.isMet && !status.isWaiting,
          onPressed: _save,
        ),
        GlButton(label: 'Batal', variant: GlButtonVariant.text, onPressed: () => context.go(Routes.signIn)),
      ],
      children: [
        Shake(
          count: status.errorCount,
          child: NewPasswordFields(
            onChanged: (password) => setState(() => _password = password),
            onSubmitted: _save,
          ),
        ),
        if (status.message case final message?) InlineMessage(message),
      ],
    );
  }
}

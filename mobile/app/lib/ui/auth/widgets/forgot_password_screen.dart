import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../../core/ui/gl_button.dart';
import '../../core/ui/gl_text_field.dart';
import '../../core/ui/gl_toast.dart';
import '../../core/ui/motion.dart';
import '../view_models/forgot_password_viewmodel.dart';
import 'auth_page.dart';

class ForgotPasswordScreen extends ConsumerStatefulWidget {
  const ForgotPasswordScreen({super.key, this.initialEmail = ''});

  final String initialEmail;

  @override
  ConsumerState<ForgotPasswordScreen> createState() => _ForgotPasswordScreenState();
}

class _ForgotPasswordScreenState extends ConsumerState<ForgotPasswordScreen> {
  late final _email = TextEditingController(text: widget.initialEmail);

  @override
  void dispose() {
    _email.dispose();
    super.dispose();
  }

  Future<void> _send() async {
    final toasts = ToastHost.of(context);
    if (!await ref.read(forgotPasswordViewModelProvider.notifier).send(_email.text)) return;
    // Never tells whether the address is registered.
    toasts.show('Bila email terdaftar, tautan atur ulang sudah dikirim.', kind: ToastKind.success);
    if (mounted) context.pop();
  }

  @override
  Widget build(BuildContext context) {
    final status = ref.watch(forgotPasswordViewModelProvider);
    return AuthPage(
      icon: LucideIcons.keyRound,
      title: 'Lupa kata sandi',
      message: 'Kami mengirim tautan atur ulang ke email akun Anda.',
      footer: [
        GlButton(
          label: 'Kirim tautan',
          isBusy: status.isBusy,
          isEnabled: !status.isWaiting,
          onPressed: _send,
        ),
      ],
      children: [
        Shake(
          count: status.errorCount,
          child: GlTextField(
            label: 'Email',
            controller: _email,
            error: status.message,
            keyboardType: TextInputType.emailAddress,
            autofillHints: const [AutofillHints.email],
            textInputAction: TextInputAction.send,
            onSubmitted: (_) => _send(),
          ),
        ),
      ],
    );
  }
}

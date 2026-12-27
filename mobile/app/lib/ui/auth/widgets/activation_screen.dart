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
import '../view_models/activation_viewmodel.dart';
import 'auth_page.dart';

/// Opened by the link in an email, which carries [linkToken].
class ActivationScreen extends ConsumerStatefulWidget {
  const ActivationScreen({super.key, required this.linkToken});

  final String linkToken;

  @override
  ConsumerState<ActivationScreen> createState() => _ActivationScreenState();
}

class _ActivationScreenState extends ConsumerState<ActivationScreen> {
  PasswordRules _password = const PasswordRules('', '');

  Future<void> _save() async {
    final toasts = ToastHost.of(context);
    final viewModel = ref.read(activationViewModelProvider.notifier);
    final greeting = await viewModel.activate(widget.linkToken, _password);
    if (greeting != null && greeting.isNotEmpty) toasts.show(greeting, kind: ToastKind.success);
  }

  @override
  Widget build(BuildContext context) {
    final status = ref.watch(activationViewModelProvider);
    return AuthPage(
      icon: LucideIcons.userCheck,
      title: 'Aktifkan akun',
      message: 'Buat kata sandi untuk akun petugas Anda.',
      hasBack: false,
      footer: [
        GlButton(
          label: 'Aktifkan akun',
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

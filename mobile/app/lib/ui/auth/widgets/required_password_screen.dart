import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../../../domain/models/password_rules.dart';
import '../../core/ui/gl_button.dart';
import '../../core/ui/gl_text_field.dart';
import '../../core/ui/gl_toast.dart';
import '../../core/ui/motion.dart';
import '../../core/ui/new_password_fields.dart';
import '../../core/view_models/change_password_viewmodel.dart';
import 'auth_page.dart';
import 'sign_out_sheet.dart';

/// The only screen of an account that must change its password first.
class RequiredPasswordScreen extends ConsumerStatefulWidget {
  const RequiredPasswordScreen({super.key});

  @override
  ConsumerState<RequiredPasswordScreen> createState() => _RequiredPasswordScreenState();
}

class _RequiredPasswordScreenState extends ConsumerState<RequiredPasswordScreen> {
  final _current = TextEditingController();
  PasswordRules _password = const PasswordRules('', '');

  @override
  void dispose() {
    _current.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    final toasts = ToastHost.of(context);
    final viewModel = ref.read(changePasswordViewModelProvider.notifier);
    if (!await viewModel.save(_current.text, _password)) return;
    toasts.show('Kata sandi diperbarui · perangkat lain keluar', kind: ToastKind.success);
  }

  @override
  Widget build(BuildContext context) {
    final status = ref.watch(changePasswordViewModelProvider);
    final isCurrentWrong = status.errorCode == 'PASSWORD_LAMA_SALAH';
    return AuthPage(
      icon: LucideIcons.keyRound,
      title: 'Ganti kata sandi',
      message: 'Masukkan kata sandi lama untuk verifikasi, lalu buat kata sandi baru.',
      hasBack: false,
      footer: [
        GlButton(
          label: 'Perbarui kata sandi',
          isBusy: status.isBusy,
          isEnabled: _current.text.isNotEmpty && _password.isMet && !status.isWaiting,
          onPressed: _save,
        ),
        GlButton(label: 'Keluar', variant: GlButtonVariant.text, onPressed: () => showSignOutSheet(context)),
      ],
      children: [
        Shake(
          count: status.errorCount,
          child: GlTextField(
            label: 'Kata sandi lama',
            controller: _current,
            isPassword: true,
            error: isCurrentWrong ? status.message : null,
            autofillHints: const [AutofillHints.password],
            textInputAction: TextInputAction.next,
            onChanged: (_) => setState(() {}),
          ),
        ),
        NewPasswordFields(onChanged: (password) => setState(() => _password = password), onSubmitted: _save),
        if (!isCurrentWrong)
          if (status.message case final message?) InlineMessage(message),
      ],
    );
  }
}

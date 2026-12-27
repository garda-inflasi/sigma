import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../../../domain/models/password_rules.dart';
import '../../core/themes/app_colors.dart';
import '../../core/themes/app_dimens.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/themes/app_tones.dart';
import '../../core/ui/gl_button.dart';
import '../../core/ui/gl_text_field.dart';
import '../../core/ui/gl_toast.dart';
import '../../core/ui/layout.dart';
import '../../core/ui/motion.dart';
import '../../core/ui/new_password_fields.dart';
import '../../core/ui/page_header.dart';
import '../../core/ui/private_screen.dart';
import '../../core/view_models/change_password_viewmodel.dart';

class ChangePasswordScreen extends ConsumerStatefulWidget {
  const ChangePasswordScreen({super.key});

  @override
  ConsumerState<ChangePasswordScreen> createState() => _ChangePasswordScreenState();
}

class _ChangePasswordScreenState extends ConsumerState<ChangePasswordScreen> {
  final _current = TextEditingController();
  PasswordRules _password = const PasswordRules('', '');

  @override
  void dispose() {
    _current.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    final toasts = ToastHost.of(context);
    if (!await ref.read(changePasswordViewModelProvider.notifier).save(_current.text, _password)) return;
    if (mounted) await Navigator.maybePop(context);
    toasts.show('Kata sandi diperbarui · perangkat lain keluar', kind: ToastKind.success);
  }

  @override
  Widget build(BuildContext context) {
    final status = ref.watch(changePasswordViewModelProvider);
    final isCurrentWrong = status.errorCode == 'PASSWORD_LAMA_SALAH';
    final accent = context.tones.accent;
    return PrivateScreen(
      child: PushedPage(
        title: 'Ganti kata sandi',
        footer: GlButton(
          label: 'Perbarui kata sandi',
          isBusy: status.isBusy,
          isEnabled: _current.text.isNotEmpty && _password.isMet && !status.isWaiting,
          onPressed: _save,
        ),
        children: [
          Text(
            'Masukkan kata sandi lama untuk verifikasi, lalu buat kata sandi baru.',
            style: context.textStyles.body.colored(context.colors.textMedium),
          ),
          Shake(
            count: status.errorCount,
            child: GlCard(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                spacing: AppDimens.cardGap,
                children: [
                  GlTextField(
                    label: 'Kata sandi lama',
                    controller: _current,
                    isPassword: true,
                    error: isCurrentWrong ? status.message : null,
                    autofillHints: const [AutofillHints.password],
                    textInputAction: TextInputAction.next,
                    onChanged: (_) => setState(() {}),
                  ),
                  NewPasswordFields(
                    onChanged: (password) => setState(() => _password = password),
                    onSubmitted: _save,
                  ),
                  if (!isCurrentWrong)
                    if (status.message case final message?) InlineMessage(message),
                ],
              ),
            ),
          ),
          NoticeBox(
            tone: accent,
            icon: LucideIcons.info,
            child: Text(
              'HP ini tetap masuk dengan sesi baru. Perangkat lain perlu masuk ulang.',
              style: context.textStyles.body.sized(13).colored(accent.ink),
            ),
          ),
        ],
      ),
    );
  }
}

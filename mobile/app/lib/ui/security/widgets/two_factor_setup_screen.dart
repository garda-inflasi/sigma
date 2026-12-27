import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/themes/app_dimens.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/ui/authenticator_setup.dart';
import '../../core/ui/gl_button.dart';
import '../../core/ui/gl_text_field.dart';
import '../../core/ui/gl_toast.dart';
import '../../core/ui/layout.dart';
import '../../core/ui/otp_field.dart';
import '../../core/ui/page_header.dart';
import '../../core/ui/private_screen.dart';
import '../../core/ui/progress.dart';
import '../../core/view_models/profile_viewmodel.dart';
import '../../core/view_models/two_factor_setup_viewmodel.dart';

/// Turning two-factor on by choice, from the profile.
class TwoFactorSetupScreen extends ConsumerStatefulWidget {
  const TwoFactorSetupScreen({super.key});

  @override
  ConsumerState<TwoFactorSetupScreen> createState() => _TwoFactorSetupScreenState();
}

class _TwoFactorSetupScreenState extends ConsumerState<TwoFactorSetupScreen> {
  final _code = TextEditingController();
  List<String>? _backupCodes;

  @override
  void dispose() {
    _code.dispose();
    super.dispose();
  }

  Future<void> _confirm() async {
    final toasts = ToastHost.of(context);
    final viewModel = ref.read(twoFactorSetupViewModelProvider.notifier);
    final codes = await viewModel.confirm(_code.text);
    if (!mounted) return;
    if (codes == null) return setState(_code.clear);
    // The new session counts at once: leaving this page early must not lose it.
    viewModel.finish();
    ref.read(profileViewModelProvider.notifier).refresh().ignore();
    setState(() => _backupCodes = codes);
    toasts.show('Autentikator aktif · simpan kode cadangan baru', kind: ToastKind.success);
  }

  void _clearError() {
    ref.read(twoFactorSetupViewModelProvider.notifier).clearError();
    setState(() {});
  }

  @override
  Widget build(BuildContext context) {
    final status = ref.watch(twoFactorSetupViewModelProvider);
    final codes = _backupCodes;
    // Not asked for again once the key is in use.
    final hasKey = codes == null && ref.watch(twoFactorSetupProvider).hasValue;
    return PrivateScreen(
      child: PushedPage(
        title: 'Atur autentikator',
        trailing: Text(codes == null ? '1 / 2' : '2 / 2', style: context.textStyles.caption.semiBold),
        footer: codes == null
            ? GlButton(
                label: 'Verifikasi & aktifkan',
                isBusy: status.isBusy,
                isEnabled: hasKey && _code.text.length == OtpField.length && !status.isWaiting,
                onPressed: _confirm,
              )
            : GlButton(label: 'Sudah saya simpan', onPressed: () => Navigator.maybePop(context)),
        children: [
          Row(
            spacing: 6,
            children: [
              const Expanded(child: ProgressBar(value: 1, height: 4)),
              Expanded(child: ProgressBar(value: codes == null ? 0 : 1, height: 4)),
            ],
          ),
          if (codes == null) ...[
            const AuthenticatorKeyCard(),
            AuthenticatorCodeCard(
              controller: _code,
              status: status,
              onChanged: _clearError,
              onSubmitted: _confirm,
            ),
            if (status.message case final message?) InlineMessage(message),
          ] else ...[
            GlCard(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                spacing: AppDimens.space3,
                children: [
                  Text('Simpan kode cadangan', style: context.textStyles.cardTitle),
                  Text(
                    'Pakai saat HP autentikator hilang. Satu kode hanya berlaku sekali, '
                    'dan daftar ini hanya tampil sekali.',
                    style: context.textStyles.caption,
                  ),
                  BackupCodes(codes),
                ],
              ),
            ),
            CopyCodesButton(codes),
          ],
        ],
      ),
    );
  }
}

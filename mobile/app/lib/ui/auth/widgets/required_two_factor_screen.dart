import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../../core/ui/authenticator_setup.dart';
import '../../core/ui/gl_button.dart';
import '../../core/ui/gl_text_field.dart';
import '../../core/ui/gl_toast.dart';
import '../../core/ui/layout.dart';
import '../../core/ui/otp_field.dart';
import '../../core/view_models/form_status.dart';
import '../../core/view_models/two_factor_setup_viewmodel.dart';
import 'auth_page.dart';
import 'sign_out_sheet.dart';

/// The only screen of an account that must turn on two-factor first.
class RequiredTwoFactorScreen extends ConsumerStatefulWidget {
  const RequiredTwoFactorScreen({super.key});

  @override
  ConsumerState<RequiredTwoFactorScreen> createState() => _RequiredTwoFactorScreenState();
}

class _RequiredTwoFactorScreenState extends ConsumerState<RequiredTwoFactorScreen> {
  final _code = TextEditingController();
  List<String>? _backupCodes;

  @override
  void dispose() {
    _code.dispose();
    super.dispose();
  }

  Future<void> _confirm() async {
    final toasts = ToastHost.of(context);
    final codes = await ref.read(twoFactorSetupViewModelProvider.notifier).confirm(_code.text);
    if (!mounted) return;
    if (codes == null) {
      if (_code.text.length == OtpField.length) setState(_code.clear);
      return;
    }
    setState(() => _backupCodes = codes);
    toasts.show('Autentikator aktif · simpan kode cadangan baru', kind: ToastKind.success);
  }

  @override
  Widget build(BuildContext context) {
    // Watched on both pages: the view model must live until the codes are saved.
    final status = ref.watch(twoFactorSetupViewModelProvider);
    return switch (_backupCodes) {
      final codes? => _codes(codes),
      null => _setup(status),
    };
  }

  Widget _setup(FormStatus status) {
    final setup = ref.watch(twoFactorSetupProvider);
    return AuthPage(
      icon: LucideIcons.shieldCheck,
      title: 'Aktifkan verifikasi 2 langkah',
      message: 'Akun Anda wajib memakai verifikasi 2 langkah sebelum mulai mencatat.',
      hasBack: false,
      footer: [
        GlButton(
          label: 'Verifikasi & aktifkan',
          isBusy: status.isBusy,
          isEnabled: setup.hasValue && _code.text.length == OtpField.length && !status.isWaiting,
          onPressed: _confirm,
        ),
        GlButton(label: 'Keluar', variant: GlButtonVariant.text, onPressed: () => showSignOutSheet(context)),
      ],
      children: [
        const AuthenticatorKeyCard(),
        AuthenticatorCodeCard(
          controller: _code,
          status: status,
          onChanged: _clearError,
          onSubmitted: _confirm,
        ),
        if (status.message case final message?) InlineMessage(message),
      ],
    );
  }

  void _clearError() {
    ref.read(twoFactorSetupViewModelProvider.notifier).clearError();
    setState(() {});
  }

  Widget _codes(List<String> codes) => AuthPage(
    icon: LucideIcons.shieldCheck,
    title: 'Simpan kode cadangan',
    message:
        'Pakai saat HP autentikator hilang. Satu kode hanya berlaku sekali, dan daftar ini hanya tampil sekali.',
    hasBack: false,
    footer: [
      CopyCodesButton(codes),
      GlButton(
        label: 'Sudah saya simpan',
        onPressed: ref.read(twoFactorSetupViewModelProvider.notifier).finish,
      ),
    ],
    children: [GlCard(child: BackupCodes(codes))],
  );
}

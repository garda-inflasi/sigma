import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:qr_flutter/qr_flutter.dart';

import '../../../domain/models/app_failure.dart';
import '../../../domain/models/two_factor_setup.dart';
import '../../core/themes/app_colors.dart';
import '../../core/themes/app_dimens.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/ui/gl_button.dart';
import '../../core/ui/gl_text_field.dart';
import '../../core/ui/gl_toast.dart';
import '../../core/ui/layout.dart';
import '../../core/ui/motion.dart';
import '../../core/ui/otp_field.dart';
import '../../core/ui/states.dart';
import '../../core/view_models/device_privacy_viewmodel.dart';
import '../../core/view_models/form_status.dart';
import '../view_models/required_two_factor_viewmodel.dart';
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
    final codes = await ref.read(requiredTwoFactorViewModelProvider.notifier).confirm(_code.text);
    if (!mounted) return;
    if (codes == null) {
      if (_code.text.length == OtpField.length) setState(_code.clear);
      return;
    }
    setState(() => _backupCodes = codes);
    toasts.show('Autentikator aktif · simpan kode cadangan baru', kind: ToastKind.success);
  }

  Future<void> _copy(String text, String message) async {
    final toasts = ToastHost.of(context);
    await ref.read(devicePrivacyRepositoryProvider).copySensitive(text);
    toasts.show(message);
  }

  @override
  Widget build(BuildContext context) {
    // Watched on both pages: the view model must live until the codes are saved.
    final status = ref.watch(requiredTwoFactorViewModelProvider);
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
        switch (setup) {
          AsyncData(:final value) => _key(value),
          AsyncError(:final error) => ErrorCard(
            message: error is AppFailure ? error.message : 'Kunci belum bisa dibuat.',
            onRetry: () => ref.invalidate(twoFactorSetupProvider),
          ),
          _ => const LoadingCards(count: 1),
        },
        _step(
          '2. Masukkan kode 6 digit',
          'Kode di aplikasi autentikator berganti tiap 30 detik.',
          Shake(
            count: status.errorCount,
            child: OtpField(
              controller: _code,
              boxHeight: 52,
              hasError: status.error != null,
              onChanged: (_) {
                ref.read(requiredTwoFactorViewModelProvider.notifier).clearError();
                setState(() {});
              },
              onSubmitted: _confirm,
            ),
          ),
        ),
        if (status.message case final message?) InlineMessage(message),
      ],
    );
  }

  Widget _key(TwoFactorSetup setup) => _step(
    '1. Tambahkan ke autentikator',
    'Buka Google Authenticator, Microsoft Authenticator, atau aplikasi sejenis.',
    Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: AppDimens.space3,
      children: [
        Center(
          child: QrImageView(data: setup.otpauthUrl, size: 168, semanticsLabel: 'Kode QR untuk autentikator'),
        ),
        Row(
          children: [
            Expanded(child: Text(setup.groupedSecret, style: context.textStyles.code)),
            GlIconButton(
              icon: LucideIcons.copy,
              semanticLabel: 'Salin kunci rahasia',
              onPressed: () => _copy(setup.secret, 'Kunci rahasia disalin'),
            ),
          ],
        ),
        GlButton(
          label: 'Buka di autentikator',
          variant: GlButtonVariant.soft,
          size: GlButtonSize.medium,
          onPressed: () =>
              ref.read(requiredTwoFactorViewModelProvider.notifier).openAuthenticator(setup.otpauthUrl),
        ),
      ],
    ),
  );

  Widget _step(String title, String help, Widget child) => GlCard(
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(title, style: context.textStyles.cardTitle),
        const SizedBox(height: AppDimens.space1),
        Text(help, style: context.textStyles.caption.colored(context.colors.textMuted)),
        const SizedBox(height: AppDimens.cardGap),
        child,
      ],
    ),
  );

  Widget _codes(List<String> codes) => AuthPage(
    icon: LucideIcons.shieldCheck,
    title: 'Simpan kode cadangan',
    message:
        'Pakai saat HP autentikator hilang. Satu kode hanya berlaku sekali, dan daftar ini hanya tampil sekali.',
    hasBack: false,
    footer: [
      GlButton(
        label: 'Salin semua',
        variant: GlButtonVariant.secondary,
        onPressed: () => _copy(codes.join('\n'), 'Kode cadangan disalin'),
      ),
      GlButton(
        label: 'Sudah saya simpan',
        onPressed: ref.read(requiredTwoFactorViewModelProvider.notifier).finish,
      ),
    ],
    children: [
      GlCard(
        child: Wrap(
          runSpacing: AppDimens.space3,
          children: [
            for (final code in codes)
              FractionallySizedBox(widthFactor: 0.5, child: Text(code, style: context.textStyles.code)),
          ],
        ),
      ),
    ],
  );
}

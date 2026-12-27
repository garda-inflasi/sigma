import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../../../domain/models/officer_profile.dart';
import '../../../routing/routes.dart';
import '../../core/themes/app_colors.dart';
import '../../core/themes/app_dimens.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/themes/app_tones.dart';
import '../../core/ui/authenticator_setup.dart';
import '../../core/ui/gl_button.dart';
import '../../core/ui/gl_toast.dart';
import '../../core/ui/layout.dart';
import '../../core/ui/page_header.dart';
import '../../core/ui/pressable.dart';
import '../../core/ui/private_screen.dart';
import '../../core/ui/states.dart';
import '../../core/view_models/profile_viewmodel.dart';
import 'password_sheet.dart';

class TwoFactorSettingsScreen extends ConsumerStatefulWidget {
  const TwoFactorSettingsScreen({super.key});

  @override
  ConsumerState<TwoFactorSettingsScreen> createState() => _TwoFactorSettingsScreenState();
}

class _TwoFactorSettingsScreenState extends ConsumerState<TwoFactorSettingsScreen> {
  /// Only from the moment they were made until this page is left.
  List<String>? _codes;

  @override
  void initState() {
    super.initState();
    Future.microtask(() => mounted ? ref.read(profileViewModelProvider.notifier).refresh() : null);
  }

  Future<void> _createCodes() async {
    final toasts = ToastHost.of(context);
    final codes = await showPasswordSheet<List<String>>(
      context,
      title: 'Buat kode cadangan baru?',
      message: 'Konfirmasi dengan kata sandi Anda. Kode cadangan lama tidak berlaku lagi.',
      action: 'Buat kode baru',
      submit: (viewModel, password) => viewModel.createBackupCodes(password),
    );
    if (codes == null || !mounted) return;
    setState(() => _codes = codes);
    toasts.show(
      '${codes.length} kode cadangan baru dibuat · kode lama tidak berlaku',
      kind: ToastKind.success,
    );
  }

  Future<bool> _disable({required String title, required String message, required String action}) async {
    final isDisabled = await showPasswordSheet<bool>(
      context,
      title: title,
      message: message,
      action: action,
      isDanger: true,
      submit: (viewModel, password) async => await viewModel.disable(password) ? true : null,
    );
    if (isDisabled != true) return false;
    if (mounted) setState(() => _codes = null);
    return true;
  }

  Future<void> _turnOff() async {
    final toasts = ToastHost.of(context);
    final isDisabled = await _disable(
      title: 'Nonaktifkan 2 langkah?',
      message: 'Konfirmasi dengan kata sandi Anda. Kode cadangan lama tidak berlaku lagi.',
      action: 'Nonaktifkan',
    );
    if (isDisabled) toasts.show('Verifikasi 2 langkah dimatikan');
  }

  /// The server has no way to replace the authenticator, so it is switched off and set up again.
  Future<void> _movePhone() async {
    final isDisabled = await _disable(
      title: 'Pindah ke HP baru?',
      message:
          'Verifikasi 2 langkah dimatikan dulu, lalu Anda memindai kode QR baru. '
          'Autentikator dan kode cadangan lama tidak berlaku lagi.',
      action: 'Lanjutkan',
    );
    if (isDisabled && mounted) await context.push(Routes.twoFactorSetup);
  }

  @override
  Widget build(BuildContext context) {
    final profile = ref.watch(profileViewModelProvider).value;
    return PrivateScreen(
      child: PushedPage(
        title: 'Verifikasi 2 langkah',
        footer: switch (profile) {
          OfficerProfile(isTwoFactorOn: true, isTwoFactorRequired: false) => GlButton(
            label: 'Nonaktifkan verifikasi 2 langkah',
            variant: GlButtonVariant.danger,
            onPressed: _turnOff,
          ),
          OfficerProfile(isTwoFactorOn: false) => GlButton(
            label: 'Aktifkan sekarang',
            onPressed: () => context.push(Routes.twoFactorSetup),
          ),
          _ => null,
        },
        children: switch (profile) {
          null => [
            ErrorCard(
              message: 'Data akun belum pernah dimuat.',
              onRetry: () => ref.read(profileViewModelProvider.notifier).refresh(),
            ),
          ],
          OfficerProfile(isTwoFactorOn: false) => [
            const _Status(isOn: false),
            Text(
              'Setelah aktif, masuk membutuhkan kata sandi dan kode 6 digit dari aplikasi autentikator. '
              'Orang yang tahu kata sandi Anda tetap tidak bisa masuk.',
              style: context.textStyles.body.colored(context.colors.textMedium),
            ),
          ],
          final profile => [
            const _Status(isOn: true),
            _backupCodes(profile),
            if (profile.isTwoFactorRequired)
              Text(
                'Akun Anda wajib memakai verifikasi 2 langkah. Untuk pindah ke HP baru, hubungi koordinator.',
                style: context.textStyles.caption,
              )
            else
              _MovePhoneRow(onPressed: _movePhone),
          ],
        },
      ),
    );
  }

  Widget _backupCodes(OfficerProfile profile) {
    final styles = context.textStyles;
    final left = profile.backupCodesLeft;
    final codes = _codes;
    final create = GlButton(
      label: 'Buat kode baru',
      variant: GlButtonVariant.soft,
      size: GlButtonSize.small,
      onPressed: _createCodes,
    );
    return GlCard(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: AppDimens.space3,
        children: [
          Row(
            children: [
              Expanded(child: Text('Kode cadangan', style: styles.sectionTitle)),
              if (left != null)
                Text(
                  '$left dari 10 tersisa',
                  style: styles.caption.semiBold.colored(
                    left == 10 ? context.tones.success.ink : context.tones.warning.ink,
                  ),
                ),
            ],
          ),
          Text(
            'Pakai saat HP autentikator hilang. Satu kode hanya berlaku sekali.'
            '${codes == null ? '' : ' Simpan sekarang: daftar ini hanya tampil sekali.'}',
            style: styles.caption,
          ),
          if (codes == null)
            create
          else ...[
            BackupCodes(codes),
            Row(
              spacing: AppDimens.space2,
              children: [
                Expanded(child: CopyCodesButton(codes)),
                Expanded(child: create),
              ],
            ),
          ],
        ],
      ),
    );
  }
}

class _Status extends StatelessWidget {
  const _Status({required this.isOn});

  final bool isOn;

  @override
  Widget build(BuildContext context) {
    final tone = isOn ? context.tones.success : context.tones.danger;
    return GlCard(
      borderColor: isOn ? null : tone.border,
      child: Row(
        spacing: AppDimens.cardGap,
        children: [
          Container(
            width: 52,
            height: 52,
            decoration: BoxDecoration(color: tone.soft, borderRadius: AppDimens.radiusMedium),
            child: Icon(isOn ? LucideIcons.shieldCheck : LucideIcons.shieldOff, size: 24, color: tone.ink),
          ),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  isOn ? 'Aktif dan melindungi akun' : 'Verifikasi 2 langkah mati',
                  style: context.textStyles.cardTitle.colored(isOn ? context.colors.text : tone.ink),
                ),
                Text(
                  isOn ? 'Aplikasi autentikator' : 'Disarankan untuk diaktifkan',
                  style: context.textStyles.caption,
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

class _MovePhoneRow extends StatelessWidget {
  const _MovePhoneRow({required this.onPressed});

  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) => Pressable(
    onPressed: onPressed,
    child: GlCard(
      child: Row(
        spacing: AppDimens.space3,
        children: [
          Container(
            width: 36,
            height: 36,
            decoration: BoxDecoration(color: context.tones.accent.soft, borderRadius: AppDimens.radiusSmall),
            child: Icon(LucideIcons.smartphone, size: 18, color: context.tones.accent.ink),
          ),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text('Pindah ke HP baru', style: context.textStyles.body.medium),
                Text('Pindai ulang kode QR di autentikator', style: context.textStyles.caption),
              ],
            ),
          ),
          Icon(LucideIcons.chevronRight, size: 18, color: context.colors.textMuted),
        ],
      ),
    ),
  );
}

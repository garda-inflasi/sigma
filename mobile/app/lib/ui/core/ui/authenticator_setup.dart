import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:qr_flutter/qr_flutter.dart';

import '../../../domain/models/app_failure.dart';
import '../themes/app_colors.dart';
import '../themes/app_dimens.dart';
import '../themes/app_text_styles.dart';
import '../view_models/device_privacy_viewmodel.dart';
import '../view_models/form_status.dart';
import '../view_models/two_factor_setup_viewmodel.dart';
import 'gl_button.dart';
import 'gl_toast.dart';
import 'layout.dart';
import 'motion.dart';
import 'otp_field.dart';
import 'states.dart';

/// First step: the key as a QR code, to copy, or to open in an authenticator on this same phone.
class AuthenticatorKeyCard extends ConsumerWidget {
  const AuthenticatorKeyCard({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final colors = context.colors;
    return switch (ref.watch(twoFactorSetupProvider)) {
      AsyncData(:final value) => _StepCard(
        title: '1. Tambahkan ke autentikator',
        help: 'Buka Google Authenticator, Microsoft Authenticator, atau aplikasi sejenis.',
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: AppDimens.space3,
          children: [
            Center(
              child: Container(
                padding: const EdgeInsets.all(AppDimens.space1),
                decoration: BoxDecoration(
                  color: colors.surface,
                  borderRadius: AppDimens.radiusHeader,
                  border: Border.all(color: colors.border),
                ),
                child: QrImageView(
                  data: value.otpauthUrl,
                  size: 168,
                  semanticsLabel: 'Kode QR untuk autentikator',
                ),
              ),
            ),
            Container(
              padding: const EdgeInsets.only(left: AppDimens.cardGap),
              decoration: BoxDecoration(
                color: colors.fill,
                borderRadius: AppDimens.radiusField,
                border: Border.all(color: colors.border),
              ),
              child: Row(
                children: [
                  Expanded(
                    child: Text(value.groupedSecret, style: context.textStyles.code.colored(colors.text)),
                  ),
                  GlIconButton(
                    icon: LucideIcons.copy,
                    semanticLabel: 'Salin kunci rahasia',
                    size: 40,
                    onPressed: () => _copy(context, ref, value.secret, 'Kunci rahasia disalin'),
                  ),
                ],
              ),
            ),
            GlButton(
              label: 'Buka di autentikator',
              variant: GlButtonVariant.soft,
              size: GlButtonSize.medium,
              onPressed: () =>
                  ref.read(twoFactorSetupViewModelProvider.notifier).openAuthenticator(value.otpauthUrl),
            ),
          ],
        ),
      ),
      AsyncError(:final error) => ErrorCard(
        message: error is AppFailure ? error.message : 'Kunci belum bisa dibuat.',
        onRetry: () => ref.invalidate(twoFactorSetupProvider),
      ),
      _ => const LoadingCards(count: 1),
    };
  }
}

/// Second step: the code that proves the key arrived.
class AuthenticatorCodeCard extends StatelessWidget {
  const AuthenticatorCodeCard({
    super.key,
    required this.controller,
    required this.status,
    required this.onChanged,
    required this.onSubmitted,
  });

  final TextEditingController controller;
  final FormStatus status;
  final VoidCallback onChanged;
  final VoidCallback onSubmitted;

  @override
  Widget build(BuildContext context) => _StepCard(
    title: '2. Masukkan kode 6 digit',
    help: 'Kode di aplikasi autentikator berganti tiap 30 detik.',
    child: Shake(
      count: status.errorCount,
      child: OtpField(
        controller: controller,
        boxHeight: 52,
        hasError: status.error != null,
        onChanged: (_) => onChanged(),
        onSubmitted: onSubmitted,
      ),
    ),
  );
}

class _StepCard extends StatelessWidget {
  const _StepCard({required this.title, required this.help, required this.child});

  final String title;
  final String help;
  final Widget child;

  @override
  Widget build(BuildContext context) => GlCard(
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(title, style: context.textStyles.cardTitle),
        const SizedBox(height: AppDimens.space1),
        Text(help, style: context.textStyles.caption),
        const SizedBox(height: AppDimens.cardGap),
        child,
      ],
    ),
  );
}

/// Backup codes in two columns. They are shown once and kept nowhere.
class BackupCodes extends StatelessWidget {
  const BackupCodes(this.codes, {super.key});

  final List<String> codes;

  @override
  Widget build(BuildContext context) => Column(
    spacing: AppDimens.space2,
    children: [
      for (var index = 0; index < codes.length; index += 2)
        Row(
          spacing: AppDimens.space2,
          children: [
            for (final position in [index, index + 1])
              Expanded(
                child: position < codes.length
                    ? Container(
                        constraints: const BoxConstraints(minHeight: 32),
                        alignment: Alignment.center,
                        decoration: BoxDecoration(
                          color: context.colors.surface,
                          borderRadius: AppDimens.radiusTag,
                          border: Border.all(color: context.colors.border),
                        ),
                        child: Text(
                          codes[position],
                          style: context.textStyles.code.colored(context.colors.text),
                        ),
                      )
                    : const SizedBox(),
              ),
          ],
        ),
    ],
  );
}

class CopyCodesButton extends ConsumerWidget {
  const CopyCodesButton(this.codes, {super.key});

  final List<String> codes;

  @override
  Widget build(BuildContext context, WidgetRef ref) => GlButton(
    label: 'Salin semua',
    variant: GlButtonVariant.secondary,
    onPressed: () => _copy(context, ref, codes.join('\n'), 'Kode cadangan disalin'),
  );
}

Future<void> _copy(BuildContext context, WidgetRef ref, String text, String message) async {
  final toasts = ToastHost.of(context);
  await ref.read(devicePrivacyRepositoryProvider).copySensitive(text);
  toasts.show(message);
}

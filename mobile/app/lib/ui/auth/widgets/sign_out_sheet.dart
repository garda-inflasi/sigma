import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../../core/themes/app_colors.dart';
import '../../core/themes/app_dimens.dart';
import '../../core/themes/app_motion.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/themes/app_tones.dart';
import '../../core/ui/choices.dart';
import '../../core/ui/gl_bottom_sheet.dart';
import '../../core/ui/gl_button.dart';
import '../../core/ui/gl_text_field.dart';
import '../../core/ui/gl_toast.dart';
import '../../core/ui/motion.dart';
import '../../core/ui/pressable.dart';
import '../../core/view_models/sync_status_viewmodel.dart';
import '../view_models/sign_out_viewmodel.dart';

Future<void> showSignOutSheet(BuildContext context) =>
    showGlBottomSheet(context, label: 'Keluar dari akun', builder: (_) => const SignOutSheet());

class SignOutSheet extends ConsumerStatefulWidget {
  const SignOutSheet({super.key});

  @override
  ConsumerState<SignOutSheet> createState() => _SignOutSheetState();
}

class _SignOutSheetState extends ConsumerState<SignOutSheet> {
  bool _isEverywhere = false;

  Future<void> _signOut({bool syncsFirst = false, bool discardQueue = false}) async {
    final toasts = ToastHost.of(context);
    if ((syncsFirst || _isEverywhere) && !ref.read(syncStatusProvider).isOnline) {
      return toasts.show(
        syncsFirst ? 'Butuh sinyal untuk sinkron.' : 'Butuh sinyal untuk keluar dari semua perangkat.',
      );
    }
    final viewModel = ref.read(signOutViewModelProvider.notifier);
    final isSignedOut = syncsFirst
        ? await viewModel.syncAndSignOut(isEverywhere: _isEverywhere)
        : await viewModel.signOut(isEverywhere: _isEverywhere, discardQueue: discardQueue);
    if (!isSignedOut) return;
    if (mounted) Navigator.pop(context);
    toasts.show('Anda telah keluar');
  }

  @override
  Widget build(BuildContext context) {
    final status = ref.watch(signOutViewModelProvider);
    final queue = ref.watch(syncStatusProvider).queue;
    final hasWork = queue.hasWork;
    return GlBottomSheet(
      footer: [
        if (hasWork) ...[
          GlButton(
            label: 'Sinkron dulu, lalu keluar',
            isBusy: status.isBusy,
            onPressed: () => _signOut(syncsFirst: true),
          ),
          GlButton(
            label: 'Keluar tanpa sinkron',
            variant: GlButtonVariant.danger,
            onPressed: status.isBusy ? null : () => _signOut(discardQueue: true),
          ),
        ] else
          GlButton(label: 'Keluar', isBusy: status.isBusy, onPressed: _signOut),
        GlButton(
          label: 'Batal',
          variant: GlButtonVariant.text,
          size: GlButtonSize.small,
          onPressed: () => Navigator.pop(context),
        ),
      ],
      children: [
        _Header(
          message: !hasWork
              ? 'Semua data sudah terkirim. Anda bisa keluar dengan aman.'
              : queue.unsentCount == 0
              ? 'Tugas yang Anda tandai selesai belum terkirim. Tanda itu hilang bila Anda keluar tanpa sinkron.'
              : 'Masih ada ${queue.unsentCount} entri belum terkirim di HP ini. '
                    'Entri tersebut ikut terhapus bila Anda keluar tanpa sinkron.',
        ),
        Column(
          spacing: AppDimens.space2,
          children: [
            _choice('HP ini saja', 'Sesi di perangkat lain tetap aktif', isEverywhere: false),
            _choice('Semua perangkat', 'Termasuk web admin dan HP lain', isEverywhere: true),
          ],
        ),
        if (status.message case final message?) InlineMessage(message),
      ],
    );
  }

  Widget _choice(String label, String help, {required bool isEverywhere}) {
    final colors = context.colors;
    final isSelected = _isEverywhere == isEverywhere;
    return Pressable(
      isSelected: isSelected,
      onPressed: () => setState(() => _isEverywhere = isEverywhere),
      child: AnimatedContainer(
        duration: AppMotion.of(context).colorChange,
        padding: const EdgeInsets.symmetric(horizontal: AppDimens.cardGap, vertical: AppDimens.space3),
        decoration: BoxDecoration(
          color: isSelected ? context.tones.accent.soft : colors.surface,
          borderRadius: AppDimens.radiusMedium,
          border: Border.all(color: isSelected ? colors.accent : colors.border),
        ),
        child: Row(
          children: [
            GlRadio(isSelected: isSelected),
            const SizedBox(width: AppDimens.space3),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                spacing: 2,
                children: [
                  Text(label, style: context.textStyles.body.medium),
                  Text(help, style: context.textStyles.caption.colored(colors.textMuted)),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _Header extends StatelessWidget {
  const _Header({required this.message});

  final String message;

  @override
  Widget build(BuildContext context) {
    final tone = context.tones.warning;
    return Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        PopIn(
          child: Container(
            width: 48,
            height: 48,
            decoration: BoxDecoration(color: tone.soft, borderRadius: AppDimens.radiusMedium),
            child: Icon(LucideIcons.triangleAlert, size: 24, color: tone.ink),
          ),
        ),
        const SizedBox(width: AppDimens.cardGap),
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            spacing: AppDimens.space1,
            children: [
              Text('Keluar dari akun?', style: context.textStyles.sheetTitle.sized(20)),
              Text(message, style: context.textStyles.body.colored(context.colors.textMedium)),
            ],
          ),
        ),
      ],
    );
  }
}

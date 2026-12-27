import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/themes/app_colors.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/ui/gl_bottom_sheet.dart';
import '../../core/ui/gl_button.dart';
import '../../core/ui/gl_text_field.dart';
import '../../core/ui/gl_toast.dart';
import '../../core/view_models/sync_status_viewmodel.dart';
import '../view_models/profile_menu_viewmodel.dart';

Future<void> showEraseDataSheet(BuildContext context) =>
    showGlBottomSheet(context, label: 'Hapus data di ponsel ini', builder: (_) => const EraseDataSheet());

class EraseDataSheet extends ConsumerWidget {
  const EraseDataSheet({super.key});

  Future<void> _erase(BuildContext context, WidgetRef ref) async {
    final toasts = ToastHost.of(context);
    final navigator = Navigator.of(context);
    if (!await ref.read(eraseDataViewModelProvider.notifier).erase()) return;
    if (navigator.mounted && navigator.canPop()) navigator.pop();
    toasts.show('Data di ponsel ini sudah dihapus', kind: ToastKind.success);
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final status = ref.watch(eraseDataViewModelProvider);
    final waiting = ref.watch(syncStatusProvider.select((status) => status.queue.unsentCount));
    final styles = context.textStyles;
    return GlBottomSheet(
      footer: [
        GlButton(
          label: waiting == 0 ? 'Hapus data' : 'Hapus data dan $waiting entri',
          variant: GlButtonVariant.danger,
          isBusy: status.isBusy,
          onPressed: () => _erase(context, ref),
        ),
        GlButton(
          label: 'Batal',
          variant: GlButtonVariant.text,
          size: GlButtonSize.small,
          onPressed: () => Navigator.pop(context),
        ),
      ],
      children: [
        Semantics(header: true, child: Text('Hapus data di ponsel ini?', style: styles.sheetTitle)),
        Text(
          'Riwayat, foto, dan sesi akun ini dihapus dari ponsel, lalu Anda keluar. '
          'Data yang sudah terkirim tetap ada di server.',
          style: styles.body.colored(context.colors.textMedium),
        ),
        if (waiting > 0)
          Text(
            'Masih ada $waiting entri belum terkirim. Entri itu ikut terhapus dan tidak bisa dikembalikan.',
            style: styles.body.semiBold.colored(context.colors.dangerInk),
          ),
        if (status.message case final message?) InlineMessage(message),
      ],
    );
  }
}

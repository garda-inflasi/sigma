import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../../../domain/models/app_notification.dart';
import '../../core/themes/app_colors.dart';
import '../../core/themes/app_dimens.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/themes/app_tones.dart';
import '../../core/ui/gl_bottom_sheet.dart';
import '../../core/ui/gl_button.dart';
import '../../core/ui/gl_toast.dart';
import '../view_models/push_viewmodel.dart';

/// Wraps everything that needs a session, so notifications are only registered and shown while somebody is signed in.
class PushNotices extends ConsumerStatefulWidget {
  const PushNotices({super.key, required this.onOpen, required this.child});

  final ValueChanged<AppNotification> onOpen;
  final Widget child;

  @override
  ConsumerState<PushNotices> createState() => _PushNoticesState();
}

class _PushNoticesState extends ConsumerState<PushNotices> {
  @override
  void initState() {
    super.initState();
    Future.microtask(_start);
  }

  Future<void> _start() async {
    if (!mounted) return;
    final viewModel = ref.read(pushViewModelProvider.notifier)..register();
    if (!await viewModel.shouldAskPermission() || !mounted) return;
    final isWanted = await showGlBottomSheet<bool>(
      context,
      label: 'Izin notifikasi',
      builder: (_) => const _PermissionSheet(),
    );
    await viewModel.answerPermission(isWanted: isWanted ?? false);
  }

  @override
  Widget build(BuildContext context) {
    ref.listen(receivedNotificationProvider, (_, received) {
      final notification = received.value;
      final message = notification?.message;
      if (notification == null || message == null) return;
      ToastHost.of(
        context,
      ).show(message, kind: ToastKind.accent, action: 'Buka', onAction: () => widget.onOpen(notification));
    });
    return widget.child;
  }
}

class _PermissionSheet extends StatelessWidget {
  const _PermissionSheet();

  @override
  Widget build(BuildContext context) {
    final tone = context.tones.accent;
    return GlBottomSheet(
      footer: [
        GlButton(label: 'Izinkan notifikasi', onPressed: () => Navigator.pop(context, true)),
        GlButton(
          label: 'Nanti saja',
          variant: GlButtonVariant.text,
          size: GlButtonSize.small,
          onPressed: () => Navigator.pop(context, false),
        ),
      ],
      children: [
        Align(
          alignment: Alignment.centerLeft,
          child: Container(
            width: 48,
            height: 48,
            decoration: BoxDecoration(color: tone.soft, borderRadius: AppDimens.radiusMedium),
            child: Icon(LucideIcons.bell, size: 24, color: tone.ink),
          ),
        ),
        Semantics(
          header: true,
          child: Text('Dapat kabar tentang tugas Anda', style: context.textStyles.sheetTitle),
        ),
        Text(
          'Kami memberi tahu saat ada tugas baru, tenggat sudah dekat, atau harga Anda perlu diperiksa. '
          'Isinya tidak memuat harga, nama, atau pasar. Tanpa izin ini, aplikasi tetap bisa dipakai sepenuhnya.',
          style: context.textStyles.body.colored(context.colors.textMedium),
        ),
      ],
    );
  }
}

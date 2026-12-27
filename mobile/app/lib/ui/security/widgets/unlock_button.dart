import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../../../domain/models/app_lock.dart';
import '../../core/themes/app_dimens.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/themes/app_tones.dart';
import '../../core/ui/gl_toast.dart';
import '../../core/ui/pressable.dart';
import '../../core/view_models/app_lock_viewmodel.dart';

/// "Buka dengan sidik jari" on the sign-in screen of a locked session. Asks once by itself.
class UnlockButton extends ConsumerStatefulWidget {
  const UnlockButton({super.key});

  @override
  ConsumerState<UnlockButton> createState() => _UnlockButtonState();
}

class _UnlockButtonState extends ConsumerState<UnlockButton> {
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _unlock();
    });
  }

  Future<void> _unlock() async {
    final toasts = ToastHost.of(context);
    final problem = await ref.read(appLockViewModelProvider.notifier).unlock();
    if (problem != null) toasts.show(problem, kind: ToastKind.error);
  }

  @override
  Widget build(BuildContext context) {
    final hasFinger = ref.watch(
      appLockViewModelProvider.select((lock) => lock.deviceLock == DeviceLock.biometric),
    );
    final tone = context.tones.accent;
    return Center(
      child: Pressable(
        onPressed: _unlock,
        child: Container(
          constraints: const BoxConstraints(minHeight: 48),
          padding: const EdgeInsets.symmetric(horizontal: AppDimens.space5, vertical: AppDimens.space2),
          decoration: BoxDecoration(
            color: tone.soft,
            borderRadius: AppDimens.radiusFull,
            border: Border.all(color: tone.border),
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            spacing: 10,
            children: [
              Icon(hasFinger ? LucideIcons.fingerprintPattern : LucideIcons.lock, size: 18, color: tone.ink),
              Flexible(
                child: Text(
                  hasFinger ? 'Buka dengan sidik jari' : 'Buka dengan PIN HP',
                  style: context.textStyles.body.semiBold.colored(tone.ink),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

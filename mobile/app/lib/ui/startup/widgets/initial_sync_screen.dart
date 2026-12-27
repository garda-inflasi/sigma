import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/themes/app_colors.dart';
import '../../core/themes/app_dimens.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/ui/brand.dart';
import '../../core/ui/layout.dart';
import '../../core/ui/progress.dart';
import '../../core/ui/states.dart';
import '../view_models/initial_sync_viewmodel.dart';

/// Shown once per account, until markets and commodities are on the phone. The router guard then moves on.
class InitialSyncScreen extends ConsumerWidget {
  const InitialSyncScreen({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final state = ref.watch(initialSyncViewModelProvider);
    final failure = state.failure;
    return Scaffold(
      body: SafeArea(
        child: ContentWidth(
          alignment: Alignment.center,
          child: Padding(
            padding: const EdgeInsets.all(AppDimens.signInPadding),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              spacing: AppDimens.space5,
              children: [
                const AppLogo(size: 56),
                Semantics(
                  liveRegion: true,
                  child: Text(
                    'Mengunduh pasar, komoditas, dan tugas…',
                    textAlign: TextAlign.center,
                    style: context.textStyles.body.medium.colored(context.colors.textMedium),
                  ),
                ),
                ProgressBar(value: state.progress),
                if (failure != null)
                  ErrorCard(
                    message: failure.isOffline
                        ? 'Unduhan pertama butuh jaringan. Sambungkan ke internet, lalu coba lagi. '
                              'Setelah itu harga bisa dicatat tanpa sinyal.'
                        : failure.message,
                    requestId: failure.requestId,
                    onRetry: ref.read(initialSyncViewModelProvider.notifier).start,
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

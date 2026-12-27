import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../domain/models/app_failure.dart';
import '../../core/themes/app_dimens.dart';
import '../../core/ui/brand.dart';
import '../../core/ui/layout.dart';
import '../../core/ui/states.dart';
import '../view_models/startup_viewmodel.dart';

/// Shown until the session and version are known. The router guard then moves on.
class StartupScreen extends ConsumerWidget {
  const StartupScreen({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final startup = ref.watch(startupViewModelProvider);
    final error = startup.isLoading ? null : startup.error;
    return Scaffold(
      body: SafeArea(
        child: ContentWidth(
          alignment: Alignment.center,
          child: Padding(
            padding: const EdgeInsets.all(AppDimens.signInPadding),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              spacing: AppDimens.space6,
              children: [
                const AppLogo(size: 72),
                if (error != null)
                  ErrorCard(
                    message: error is AppFailure ? error.message : 'Aplikasi tidak bisa dibuka.',
                    onRetry: ref.read(startupViewModelProvider.notifier).retry,
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

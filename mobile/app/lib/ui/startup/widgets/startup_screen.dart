import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../domain/models/app_failure.dart';
import '../view_models/startup_viewmodel.dart';

class StartupScreen extends ConsumerWidget {
  const StartupScreen({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final state = ref.watch(startupViewModelProvider);
    return Scaffold(
      body: SafeArea(
        child: Center(
          child: switch (state) {
            AsyncValue(isLoading: true) => const CircularProgressIndicator(),
            AsyncValue(:final error?) => _StartupError(
              message: error is AppFailure ? error.message : 'Aplikasi tidak bisa dibuka.',
              onRetry: ref.read(startupViewModelProvider.notifier).retry,
            ),
            AsyncValue(:final value?) => Text(
              value.isUpdateRequired ? 'Perbarui aplikasi untuk melanjutkan.' : 'Garda Lapangan',
            ),
            _ => const CircularProgressIndicator(),
          },
        ),
      ),
    );
  }
}

class _StartupError extends StatelessWidget {
  const _StartupError({required this.message, required this.onRetry});

  final String message;
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) {
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        Text(message, textAlign: TextAlign.center),
        TextButton(onPressed: onRetry, child: const Text('Coba lagi')),
      ],
    );
  }
}

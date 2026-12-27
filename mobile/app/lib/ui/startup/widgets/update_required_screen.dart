import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/themes/app_colors.dart';
import '../../core/themes/app_dimens.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/ui/brand.dart';
import '../../core/ui/gl_button.dart';
import '../../core/ui/layout.dart';
import '../view_models/startup_viewmodel.dart';

/// The only screen a version below the minimum can open. The queue is never touched.
class UpdateRequiredScreen extends ConsumerWidget {
  const UpdateRequiredScreen({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final version = ref.watch(startupViewModelProvider).value?.version;
    final body = context.textStyles.body.colored(context.colors.textMedium);
    return Scaffold(
      body: SafeArea(
        child: ContentWidth(
          alignment: Alignment.center,
          child: SingleChildScrollView(
            padding: const EdgeInsets.all(AppDimens.signInPadding),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              spacing: AppDimens.space4,
              children: [
                const Align(child: AppLogo(size: 56)),
                Text('Perbarui aplikasi', textAlign: TextAlign.center, style: context.textStyles.screenTitle),
                Text(
                  version?.message ?? 'Aplikasi perlu diperbarui.',
                  textAlign: TextAlign.center,
                  style: body,
                ),
                Text(
                  'Harga yang belum terkirim tetap aman di HP ini.',
                  textAlign: TextAlign.center,
                  style: body,
                ),
                if (version?.storeUrl != null)
                  GlButton(
                    label: 'Perbarui',
                    onPressed: ref.read(startupViewModelProvider.notifier).openStore,
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

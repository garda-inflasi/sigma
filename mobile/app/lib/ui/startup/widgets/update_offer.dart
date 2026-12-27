import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../domain/models/app_version.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/ui/gl_bottom_sheet.dart';
import '../../core/ui/gl_button.dart';
import '../view_models/startup_viewmodel.dart';

/// Offers a newer version once, over [child], and never over sign-in.
class UpdateOffer extends ConsumerStatefulWidget {
  const UpdateOffer({super.key, required this.child});

  final Widget child;

  @override
  ConsumerState<UpdateOffer> createState() => _UpdateOfferState();
}

class _UpdateOfferState extends ConsumerState<UpdateOffer> {
  bool _isOpen = false;

  @override
  void initState() {
    super.initState();
    ref.listenManual(startupViewModelProvider, (_, startup) {
      final version = startup.value?.version;
      if (version?.offeredVersion == null || _isOpen) return;
      _isOpen = true;
      WidgetsBinding.instance.addPostFrameCallback((_) => _offer(version!));
    }, fireImmediately: true);
  }

  Future<void> _offer(AppVersion version) async {
    if (!mounted) return;
    final viewModel = ref.read(startupViewModelProvider.notifier);
    final wantsUpdate = await showGlBottomSheet<bool>(
      context,
      label: 'Versi baru tersedia',
      builder: (context) => GlBottomSheet(
        footer: [
          if (version.storeUrl != null)
            GlButton(label: 'Perbarui', onPressed: () => Navigator.pop(context, true)),
          GlButton(
            label: 'Nanti',
            variant: GlButtonVariant.secondary,
            onPressed: () => Navigator.pop(context, false),
          ),
        ],
        children: [
          Text('Versi ${version.offeredVersion} tersedia', style: context.textStyles.sheetTitle),
          if (version.message != null) Text(version.message!, style: context.textStyles.body),
        ],
      ),
    );
    _isOpen = false;
    if (wantsUpdate ?? false) await viewModel.openStore();
    await viewModel.postponeUpdate();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

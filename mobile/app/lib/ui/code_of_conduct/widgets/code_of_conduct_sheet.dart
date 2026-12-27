import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../../../domain/models/app_failure.dart';
import '../../../domain/models/code_of_conduct.dart';
import '../../core/themes/app_colors.dart';
import '../../core/themes/app_dimens.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/ui/choices.dart';
import '../../core/ui/gl_bottom_sheet.dart';
import '../../core/ui/gl_button.dart';
import '../../core/ui/gl_toast.dart';
import '../../core/ui/states.dart';
import '../view_models/code_of_conduct_viewmodel.dart';

/// True when the officer agreed, so saving can go on. Closing it changes nothing.
Future<bool> showCodeOfConductSheet(BuildContext context) async =>
    await showGlBottomSheet<bool>(
      context,
      label: 'Setujui kode etik dulu',
      builder: (_) => const CodeOfConductSheet(),
    ) ??
    false;

class CodeOfConductSheet extends ConsumerStatefulWidget {
  const CodeOfConductSheet({super.key});

  @override
  ConsumerState<CodeOfConductSheet> createState() => _CodeOfConductSheetState();
}

class _CodeOfConductSheetState extends ConsumerState<CodeOfConductSheet> {
  bool _isChecked = false;
  bool _isBusy = false;

  Future<void> _accept() async {
    final toasts = ToastHost.of(context);
    if (!_isChecked) {
      return toasts.show('Centang pernyataan persetujuan dulu', kind: ToastKind.error);
    }
    setState(() => _isBusy = true);
    final problem = await ref.read(codeOfConductViewModelProvider.notifier).accept();
    if (!mounted) return;
    setState(() => _isBusy = false);
    if (problem != null) return toasts.show(problem, kind: ToastKind.error);
    Navigator.pop(context, true);
  }

  @override
  Widget build(BuildContext context) {
    final code = ref.watch(codeOfConductViewModelProvider);
    final version = code.value?.version;
    return GlBottomSheet(
      footer: [
        if (code.value != null) ...[
          GlCheckboxRow(
            label: 'Saya telah membaca dan menyetujui',
            isChecked: _isChecked,
            onChanged: (value) => setState(() => _isChecked = value),
          ),
          GlButton(
            label: 'Setuju & simpan harga',
            isEnabled: _isChecked,
            isBusy: _isBusy,
            onPressed: _accept,
          ),
        ],
      ],
      children: [
        Align(
          alignment: Alignment.centerLeft,
          child: Container(
            width: 52,
            height: 52,
            decoration: BoxDecoration(color: context.colors.accentSoft, borderRadius: AppDimens.radiusMedium),
            child: Icon(LucideIcons.fileText, size: 26, color: context.colors.accentInk),
          ),
        ),
        Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: AppDimens.space1,
          children: [
            Semantics(
              header: true,
              child: Text('Setujui kode etik dulu', style: context.textStyles.sheetTitle),
            ),
            Text(
              version == null
                  ? 'Sekali per versi, sebelum kiriman harga pertama.'
                  : 'Sekali per versi ($version), sebelum kiriman harga pertama.',
              style: context.textStyles.body.colored(context.colors.textMedium),
            ),
          ],
        ),
        switch (code) {
          AsyncValue(:final error?, isLoading: false) => ErrorCard(
            message: error is AppFailure ? error.message : 'Kode etik tidak bisa dibuka.',
            onRetry: ref.read(codeOfConductViewModelProvider.notifier).retry,
          ),
          AsyncData(:final value?) => _Points(value.points),
          AsyncData() => const EmptyState(title: 'Belum ada kode etik yang berlaku.'),
          _ => const LoadingCards(count: 1),
        },
      ],
    );
  }
}

class _Points extends StatelessWidget {
  const _Points(this.points);

  final List<CodeOfConductPoint> points;

  @override
  Widget build(BuildContext context) => Container(
    padding: const EdgeInsets.all(AppDimens.space4),
    decoration: BoxDecoration(color: context.colors.fill, borderRadius: AppDimens.radiusMedium),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: AppDimens.space1,
      children: [
        for (final point in points)
          Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              ExcludeSemantics(
                child: Text('•  ', style: context.textStyles.body.sized(13).colored(context.colors.text)),
              ),
              Expanded(
                child: Text(
                  point.title ?? point.text,
                  style: context.textStyles.body.sized(13).colored(context.colors.text),
                ),
              ),
            ],
          ),
      ],
    ),
  );
}

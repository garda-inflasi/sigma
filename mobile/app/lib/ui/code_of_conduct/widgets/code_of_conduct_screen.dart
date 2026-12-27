import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../../../domain/models/app_failure.dart';
import '../../../domain/models/code_of_conduct.dart';
import '../../core/formatters.dart';
import '../../core/themes/app_colors.dart';
import '../../core/themes/app_dimens.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/themes/app_tones.dart';
import '../../core/ui/choices.dart';
import '../../core/ui/gl_button.dart';
import '../../core/ui/gl_toast.dart';
import '../../core/ui/layout.dart';
import '../../core/ui/page_header.dart';
import '../../core/ui/states.dart';
import '../view_models/code_of_conduct_viewmodel.dart';

class CodeOfConductScreen extends ConsumerStatefulWidget {
  const CodeOfConductScreen({super.key});

  @override
  ConsumerState<CodeOfConductScreen> createState() => _CodeOfConductScreenState();
}

class _CodeOfConductScreenState extends ConsumerState<CodeOfConductScreen> {
  bool _isChecked = false;
  bool _isBusy = false;

  Future<void> _accept(CodeOfConduct code) async {
    final toasts = ToastHost.of(context);
    if (!_isChecked) {
      return toasts.show('Centang pernyataan persetujuan dulu', kind: ToastKind.error);
    }
    setState(() => _isBusy = true);
    final problem = await ref.read(codeOfConductViewModelProvider.notifier).accept();
    if (mounted) setState(() => _isBusy = false);
    toasts.show(
      problem ?? 'Kode etik ${code.version} disetujui',
      kind: problem == null ? ToastKind.success : ToastKind.error,
    );
  }

  @override
  Widget build(BuildContext context) {
    final code = ref.watch(codeOfConductViewModelProvider);
    final loaded = code.value;
    return PushedPage(
      title: 'Kode etik pencacah',
      trailing: loaded == null ? null : Text(loaded.version, style: context.textStyles.code),
      footer: loaded == null ? null : _footer(loaded),
      children: switch (code) {
        AsyncValue(:final error?, isLoading: false) => [
          ErrorCard(
            message: error is AppFailure ? error.message : 'Kode etik tidak bisa dibuka.',
            requestId: error is AppFailure ? error.requestId : null,
            onRetry: ref.read(codeOfConductViewModelProvider.notifier).retry,
          ),
        ],
        AsyncData(value: null) => const [EmptyState(title: 'Belum ada kode etik yang berlaku.')],
        AsyncData(:final value?) => _content(value),
        _ => const [LoadingCards()],
      },
    );
  }

  List<Widget> _content(CodeOfConduct code) {
    final styles = context.textStyles;
    return [
      if (code.acceptedAt case final acceptedAt?) _AcceptedBox(acceptedAt),
      GlListCard(
        children: [
          for (final (index, point) in code.points.indexed)
            Padding(
              padding: const EdgeInsets.all(AppDimens.space4),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                spacing: AppDimens.space3,
                children: [
                  _Number(index + 1),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      spacing: 2,
                      children: [
                        if (point.title case final title?) Text(title, style: styles.body.semiBold),
                        Text(point.text, style: styles.body.sized(13).colored(context.colors.textMedium)),
                      ],
                    ),
                  ),
                ],
              ),
            ),
        ],
      ),
      Text(
        'Persetujuan diminta ulang setiap ada versi baru, sebelum kiriman harga berikutnya.',
        style: styles.caption,
      ),
    ];
  }

  Widget _footer(CodeOfConduct code) => Column(
    mainAxisSize: MainAxisSize.min,
    spacing: AppDimens.space2,
    children: [
      GlCheckboxRow(
        label: 'Saya telah membaca dan menyetujui kode etik ini',
        isChecked: code.isAccepted || _isChecked,
        onChanged: code.isAccepted ? null : (value) => setState(() => _isChecked = value),
      ),
      GlButton(
        label: code.isAccepted ? 'Sudah disetujui' : 'Setuju',
        isEnabled: !code.isAccepted && _isChecked,
        isBusy: _isBusy,
        onPressed: code.isAccepted ? null : () => _accept(code),
      ),
    ],
  );
}

class _AcceptedBox extends StatelessWidget {
  const _AcceptedBox(this.acceptedAt);

  final DateTime acceptedAt;

  @override
  Widget build(BuildContext context) {
    final tone = context.tones.success;
    return GlCard(
      color: tone.soft,
      borderColor: tone.border,
      borderRadius: AppDimens.radiusMedium,
      shadow: const [],
      child: Row(
        spacing: AppDimens.space3,
        children: [
          Icon(LucideIcons.check, size: 20, color: tone.ink),
          Expanded(
            child: Text(
              'Disetujui pada ${formatDateTime(acceptedAt)}',
              style: context.textStyles.body.medium.colored(tone.ink),
            ),
          ),
        ],
      ),
    );
  }
}

class _Number extends StatelessWidget {
  const _Number(this.number);

  final int number;

  @override
  Widget build(BuildContext context) => Container(
    width: 26,
    height: 26,
    alignment: Alignment.center,
    decoration: BoxDecoration(color: context.colors.accentSoft, shape: BoxShape.circle),
    child: Text(
      '$number',
      textScaler: TextScaler.noScaling,
      style: context.textStyles.caption.bold.colored(context.colors.accentInk),
    ),
  );
}

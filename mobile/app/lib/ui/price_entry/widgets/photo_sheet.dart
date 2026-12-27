import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../../../domain/models/evidence_photo.dart';
import '../../../domain/models/location.dart';
import '../../core/formatters.dart';
import '../../core/themes/app_colors.dart';
import '../../core/themes/app_dimens.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/ui/gl_bottom_sheet.dart';
import '../../core/ui/gl_button.dart';
import '../../core/ui/gl_text_field.dart';
import '../../core/ui/gl_toast.dart';
import '../../core/ui/layout.dart';
import '../../core/ui/photo_tile.dart';
import '../../core/ui/pressable.dart';
import '../view_models/price_entry_viewmodel.dart';

Future<void> showPhotoSheet(BuildContext context) =>
    showGlBottomSheet(context, label: 'Foto bukti', builder: (_) => const PhotoSheet());

class PhotoSheet extends ConsumerStatefulWidget {
  const PhotoSheet({super.key});

  @override
  ConsumerState<PhotoSheet> createState() => _PhotoSheetState();
}

class _PhotoSheetState extends ConsumerState<PhotoSheet> {
  bool _isCameraDenied = false;

  Future<void> _take(PhotoOrigin origin) async {
    final toasts = ToastHost.of(context);
    try {
      final photo = await ref.read(priceEntryViewModelProvider.notifier).takePhoto(origin);
      if (photo == null) return;
      toasts.show('Foto siap · dikompres ${formatMegabytes(photo.sizeBytes)}', kind: ToastKind.success);
    } on PhotoException catch (error) {
      switch (error.problem) {
        case PhotoProblem.cameraDenied:
          if (mounted) setState(() => _isCameraDenied = true);
        case PhotoProblem.unsupportedFormat:
          toasts.show('Format harus JPEG, PNG, atau WebP', kind: ToastKind.error);
        case PhotoProblem.unreadable:
          toasts.show('Gambar tidak bisa dibaca', kind: ToastKind.error);
      }
    }
  }

  void _remove() {
    ref.read(priceEntryViewModelProvider.notifier).removePhoto();
    ToastHost.of(context).show('Foto dihapus');
  }

  @override
  Widget build(BuildContext context) {
    final state = ref.watch(priceEntryViewModelProvider);
    final photo = state.photo;
    final Widget content;
    if (state.isCompressing) {
      content = const PhotoTile(state: PhotoTileState.compressing, message: 'Mengompres foto…');
    } else if (photo != null) {
      content = _Preview(photo: photo, location: state.location);
    } else {
      content = Row(
        spacing: 10,
        children: [
          Expanded(
            child: _Source(
              icon: LucideIcons.camera,
              title: 'Ambil foto',
              detail: 'Kamera belakang',
              isPrimary: true,
              onPressed: () => _take(PhotoOrigin.camera),
            ),
          ),
          Expanded(
            child: _Source(
              icon: LucideIcons.upload,
              title: 'Unggah galeri',
              detail: 'JPEG, PNG, WebP',
              onPressed: () => _take(PhotoOrigin.gallery),
            ),
          ),
        ],
      );
    }
    return GlBottomSheet(
      footer: [
        if (photo != null && !state.isCompressing) ...[
          Row(
            spacing: AppDimens.space2,
            children: [
              Expanded(
                child: GlButton(
                  label: 'Ambil ulang',
                  leading: const Icon(LucideIcons.camera),
                  variant: GlButtonVariant.secondary,
                  size: GlButtonSize.medium,
                  onPressed: () => _take(PhotoOrigin.camera),
                ),
              ),
              Expanded(
                child: GlButton(
                  label: 'Hapus foto',
                  variant: GlButtonVariant.danger,
                  size: GlButtonSize.medium,
                  onPressed: _remove,
                ),
              ),
            ],
          ),
          GlButton(label: 'Pakai foto ini', onPressed: () => Navigator.pop(context)),
        ],
      ],
      children: [
        Row(
          crossAxisAlignment: CrossAxisAlignment.baseline,
          textBaseline: TextBaseline.alphabetic,
          children: [
            Expanded(
              child: Semantics(header: true, child: Text('Foto bukti', style: context.textStyles.sheetTitle)),
            ),
            Text('Dikompres otomatis < 1 MB', style: context.textStyles.caption),
          ],
        ),
        content,
        if (_isCameraDenied) ...[
          const InlineMessage('Izin kamera dimatikan. Buka pengaturan HP untuk menyalakannya.'),
          GlButton(
            label: 'Buka pengaturan',
            variant: GlButtonVariant.secondary,
            size: GlButtonSize.medium,
            onPressed: ref.read(priceEntryViewModelProvider.notifier).openSettings,
          ),
        ],
        if (photo == null)
          Text(
            'Pastikan label harga terbaca jelas. Foto dikirim terpisah setelah harga tersimpan, '
            'jadi aman saat sinyal lemah.',
            style: context.textStyles.caption,
          ),
      ],
    );
  }
}

class _Source extends StatelessWidget {
  const _Source({
    required this.icon,
    required this.title,
    required this.detail,
    required this.onPressed,
    this.isPrimary = false,
  });

  final IconData icon;
  final String title;
  final String detail;
  final bool isPrimary;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final box = Container(
      constraints: const BoxConstraints(minHeight: 140),
      width: double.infinity,
      padding: const EdgeInsets.all(AppDimens.space3),
      decoration: BoxDecoration(
        color: isPrimary ? colors.primary : colors.accentSoft,
        borderRadius: AppDimens.radiusHeader,
      ),
      child: Column(
        mainAxisAlignment: MainAxisAlignment.center,
        spacing: AppDimens.space1,
        children: [
          Icon(icon, size: 28, color: isPrimary ? colors.accentOnPrimary : colors.accentInk),
          const SizedBox(height: AppDimens.space1),
          Text(
            title,
            textAlign: TextAlign.center,
            style: context.textStyles.body.semiBold.colored(isPrimary ? colors.onPrimary : colors.accentInk),
          ),
          Text(
            detail,
            textAlign: TextAlign.center,
            style: context.textStyles.caption.colored(isPrimary ? colors.onPrimaryMuted : colors.accentInk),
          ),
        ],
      ),
    );
    return Pressable(
      onPressed: onPressed,
      semanticLabel: '$title, $detail',
      child: isPrimary
          ? box
          : DashedBorder(color: context.colors.accent, borderRadius: AppDimens.radiusHeader, child: box),
    );
  }
}

class _Preview extends StatelessWidget {
  const _Preview({required this.photo, required this.location});

  final EvidencePhoto photo;
  final RecordedLocation? location;

  @override
  Widget build(BuildContext context) => Stack(
    children: [
      PhotoTile(state: PhotoTileState.ready, image: FileImage(File(photo.path)), height: 240),
      // Only on the screen: the picture itself stays untouched.
      if (location case final location?)
        Positioned(
          top: 10,
          right: 10,
          child: _DarkLabel(
            '${location.latitude.toStringAsFixed(4)}, ${location.longitude.toStringAsFixed(4)}',
          ),
        ),
      Positioned(
        left: 10,
        bottom: 10,
        child: _DarkLabel(
          'JPEG · ${formatMegabytes(photo.sizeBytes)} '
          '(asli ${formatMegabytes(photo.originalSizeBytes, decimals: 1)})',
        ),
      ),
    ],
  );
}

class _DarkLabel extends StatelessWidget {
  const _DarkLabel(this.text);

  final String text;

  @override
  Widget build(BuildContext context) => Container(
    padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
    decoration: BoxDecoration(color: context.colors.primary, borderRadius: AppDimens.radiusFull),
    child: Text(text, style: context.textStyles.caption.semiBold.sized(11).colored(context.colors.onPrimary)),
  );
}

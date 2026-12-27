import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../themes/app_colors.dart';
import '../themes/app_dimens.dart';
import '../themes/app_text_styles.dart';
import '../themes/app_tones.dart';
import 'motion.dart';

enum PhotoTileState { none, compressing, ready, failed }

/// Proof photo: a thumbnail in rows (40 or 48), or the full width of a sheet when [size] is null.
class PhotoTile extends StatelessWidget {
  const PhotoTile({
    super.key,
    required this.state,
    this.image,
    this.size,
    this.height = 200,
    this.name,
    this.message,
  });

  final PhotoTileState state;

  /// Required when ready.
  final ImageProvider? image;
  final double? size;

  /// Used without [size].
  final double height;

  /// Gives the initial and its colour when there is no photo.
  final String? name;

  /// Under the icon of a large tile.
  final String? message;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final size = this.size;
    final radius = switch (size) {
      null => AppDimens.radiusHeader,
      <= 40 => AppDimens.radiusThumbnail,
      _ => AppDimens.radiusField,
    };
    final image = this.image;
    final name = this.name;
    final Widget content;
    Color background = colors.fillStrong;
    if (state == PhotoTileState.ready && image != null) {
      final ratio = MediaQuery.devicePixelRatioOf(context);
      content = PopIn(
        child: Image(
          // Decoding at display size keeps long lists light.
          image: size == null ? image : ResizeImage(image, width: (size * ratio).round()),
          fit: BoxFit.cover,
          width: double.infinity,
          height: double.infinity,
          semanticLabel: 'Foto bukti',
          errorBuilder: (_, _, _) => Icon(LucideIcons.image, color: colors.textMuted),
        ),
      );
    } else if (state == PhotoTileState.none && size != null && name != null && name.isNotEmpty) {
      final (soft, ink) =
          colors.initials[name.codeUnits.fold(0, (sum, unit) => sum + unit) % colors.initials.length];
      background = soft;
      content = Text(
        name[0].toUpperCase(),
        textScaler: TextScaler.noScaling,
        style: context.textStyles.cardTitle.colored(ink),
      );
    } else {
      final ink = state == PhotoTileState.failed ? context.tones.danger.ink : colors.textMedium;
      if (state == PhotoTileState.failed) background = context.tones.danger.soft;
      final isWorking = state == PhotoTileState.compressing;
      content = Column(
        mainAxisAlignment: MainAxisAlignment.center,
        spacing: AppDimens.space2,
        children: [
          Spin(
            isActive: isWorking,
            child: Icon(
              isWorking
                  ? LucideIcons.refreshCw
                  : size == null
                  ? LucideIcons.image
                  : LucideIcons.camera,
              size: size == null ? 34 : 20,
              color: ink,
            ),
          ),
          if (size == null && message != null)
            Text(
              message!,
              style: context.textStyles.body.sized(13).colored(ink),
              textAlign: TextAlign.center,
            ),
        ],
      );
    }
    return ClipRRect(
      borderRadius: radius,
      child: Container(
        width: size ?? double.infinity,
        height: size ?? height,
        alignment: Alignment.center,
        color: background,
        child: content,
      ),
    );
  }
}

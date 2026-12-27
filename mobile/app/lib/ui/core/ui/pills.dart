import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../../../domain/models/network_state.dart';
import '../themes/app_colors.dart';
import '../themes/app_dimens.dart';
import '../themes/app_motion.dart';
import '../themes/app_text_styles.dart';
import '../themes/app_tones.dart';
import 'motion.dart';
import 'pressable.dart';

class StatusPill extends StatelessWidget {
  const StatusPill({
    super.key,
    required this.label,
    required this.tone,
    this.height = 26,
    this.isLive = false,
  });

  final String label;
  final Tone tone;

  /// 26 on cards, 24 in the queue, 22 in the history.
  final double height;
  final bool isLive;

  @override
  Widget build(BuildContext context) => Container(
    constraints: BoxConstraints(minHeight: height),
    padding: EdgeInsets.symmetric(horizontal: height < 24 ? AppDimens.space2 : 10),
    decoration: BoxDecoration(color: tone.soft, borderRadius: AppDimens.radiusFull),
    child: Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        LiveDot(color: tone.dot, isLive: isLive),
        const SizedBox(width: 6),
        Flexible(
          child: Text(
            label,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: context.textStyles.caption.semiBold.sized(height < 26 ? 11 : 12).colored(tone.ink),
          ),
        ),
      ],
    ),
  );
}

/// The five states of the queue, first match wins.
sealed class SyncPillState {
  const SyncPillState();

  factory SyncPillState.of({
    required bool isOnline,
    required int sending,
    required int waiting,
    required int conflicts,
  }) {
    if (!isOnline) return SyncOffline(waiting);
    if (sending > 0) return SyncSending(sending);
    if (waiting > 0) return SyncWaiting(waiting);
    if (conflicts > 0) return SyncConflicts(conflicts);
    return const SyncDone();
  }
}

class SyncOffline extends SyncPillState {
  const SyncOffline(this.waiting);
  final int waiting;
}

class SyncSending extends SyncPillState {
  const SyncSending(this.count);
  final int count;
}

class SyncWaiting extends SyncPillState {
  const SyncWaiting(this.count);
  final int count;
}

class SyncConflicts extends SyncPillState {
  const SyncConflicts(this.count);
  final int count;
}

class SyncDone extends SyncPillState {
  const SyncDone();
}

class SyncPill extends StatelessWidget {
  const SyncPill({super.key, required this.state, required this.onPressed});

  final SyncPillState state;
  final VoidCallback? onPressed;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final tones = context.tones;
    final (String label, Color background, Color ink, IconData icon) = switch (state) {
      SyncOffline(waiting: 0) => ('Offline', colors.segment, colors.primary, LucideIcons.cloudOff),
      SyncOffline(:final waiting) => (
        'Offline · $waiting',
        colors.segment,
        colors.primary,
        LucideIcons.cloudOff,
      ),
      SyncSending(:final count) => (
        'Mengirim $count',
        tones.accent.soft,
        tones.accent.ink,
        LucideIcons.refreshCw,
      ),
      SyncWaiting(:final count) => (
        '$count belum terkirim',
        tones.warning.soft,
        tones.warning.ink,
        LucideIcons.cloudUpload,
      ),
      SyncConflicts(:final count) => (
        '$count perlu dicek',
        tones.danger.soft,
        tones.danger.ink,
        LucideIcons.triangleAlert,
      ),
      SyncDone() => ('Semua terkirim', tones.success.soft, tones.success.ink, LucideIcons.check),
    };
    return Pressable(
      onPressed: onPressed,
      semanticLabel: 'Status sinkron: $label. Buka pusat sinkronisasi',
      child: AnimatedContainer(
        duration: AppMotion.of(context).colorChange,
        constraints: const BoxConstraints(minHeight: 36),
        padding: const EdgeInsets.symmetric(horizontal: AppDimens.space3),
        decoration: BoxDecoration(color: background, borderRadius: AppDimens.radiusFull),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Spin(
              isActive: state is SyncSending,
              child: Icon(icon, size: 16, color: ink),
            ),
            const SizedBox(width: 6),
            Text(label, style: context.textStyles.header.sized(12).colored(ink)),
          ],
        ),
      ),
    );
  }
}

class NetworkPill extends StatelessWidget {
  const NetworkPill({super.key, required this.state, this.onPressed});

  final NetworkState state;
  final VoidCallback? onPressed;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final tones = context.tones;
    final (String label, Color background, Color ink, Color dot) = switch (state) {
      NetworkState.offline => ('Offline', colors.segment, colors.primary, colors.textMuted),
      NetworkState.wifi => ('Online · Wi-Fi', tones.accent.soft, tones.accent.ink, tones.accent.dot),
      NetworkState.cellular => ('Online · seluler', tones.accent.soft, tones.accent.ink, tones.accent.dot),
    };
    return Pressable(
      onPressed: onPressed,
      isButton: onPressed != null,
      semanticLabel: 'Jaringan: $label',
      child: Container(
        constraints: const BoxConstraints(minHeight: 32),
        padding: const EdgeInsets.symmetric(horizontal: 10),
        decoration: BoxDecoration(color: background, borderRadius: AppDimens.radiusFull),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            LiveDot(color: dot, size: 7, isLive: state != NetworkState.offline),
            const SizedBox(width: 6),
            Text(label, style: context.textStyles.caption.semiBold.colored(ink)),
          ],
        ),
      ),
    );
  }
}

/// Filter or market choice, 36 or 34 high.
class GlChip extends StatelessWidget {
  const GlChip({
    super.key,
    required this.label,
    required this.isSelected,
    required this.onPressed,
    this.count,
    this.height = 36,
    this.semanticLabel,
  });

  /// Replaces the label for the screen reader.
  final String? semanticLabel;

  final String label;
  final int? count;
  final bool isSelected;
  final VoidCallback? onPressed;
  final double height;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final ink = isSelected ? colors.onPrimary : colors.text;
    return Pressable(
      onPressed: onPressed,
      isSelected: isSelected,
      semanticLabel: semanticLabel ?? (count == null ? label : '$label, $count'),
      child: AnimatedContainer(
        duration: AppMotion.of(context).colorChange,
        constraints: BoxConstraints(minHeight: height),
        padding: const EdgeInsets.symmetric(horizontal: AppDimens.cardGap),
        decoration: BoxDecoration(
          color: isSelected ? colors.primary : colors.surface,
          borderRadius: AppDimens.radiusFull,
          border: Border.all(color: isSelected ? colors.primary : colors.border),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(label, style: context.textStyles.body.medium.sized(13).colored(ink)),
            if (count != null) ...[
              const SizedBox(width: 6),
              Text(
                '$count',
                style: context.textStyles.caption.medium.colored(
                  isSelected ? colors.onPrimaryMuted : colors.textMuted,
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }
}

/// Where a price was recorded: a small tag in rows, a dark chip in sheets.
class LocationTag extends StatelessWidget {
  const LocationTag({super.key, required this.latitude, required this.longitude, this.isChip = false});

  final double? latitude;
  final double? longitude;
  final bool isChip;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final (latitude, longitude) = (this.latitude, this.longitude);
    final hasLocation = latitude != null && longitude != null;
    final label = hasLocation
        ? '${latitude.toStringAsFixed(4)}, ${longitude.toStringAsFixed(4)}'
        : 'Tanpa lokasi';
    final ink = isChip ? colors.surface : (hasLocation ? colors.accentInk : colors.textMuted);
    final content = Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        Icon(LucideIcons.mapPin, size: isChip ? 14 : 12, color: isChip ? colors.accentOnPrimary : ink),
        SizedBox(width: isChip ? 6 : AppDimens.space1),
        Flexible(
          child: Text(
            label,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: context.textStyles.code.sized(isChip ? 12 : 11).colored(ink),
          ),
        ),
      ],
    );
    if (!isChip) return content;
    return Container(
      constraints: const BoxConstraints(minHeight: 30),
      padding: const EdgeInsets.symmetric(horizontal: 10),
      decoration: BoxDecoration(color: colors.primary, borderRadius: AppDimens.radiusFull),
      child: content,
    );
  }
}

/// Short fact in words, next to a [LocationTag].
class TextChip extends StatelessWidget {
  const TextChip(this.label, this.tone, {super.key});

  final String label;
  final Tone tone;

  @override
  Widget build(BuildContext context) => Container(
    constraints: const BoxConstraints(minHeight: 30),
    padding: const EdgeInsets.symmetric(horizontal: 10),
    decoration: BoxDecoration(color: tone.soft, borderRadius: AppDimens.radiusFull),
    child: Row(
      mainAxisSize: MainAxisSize.min,
      children: [Text(label, style: context.textStyles.caption.semiBold.colored(tone.ink))],
    ),
  );
}

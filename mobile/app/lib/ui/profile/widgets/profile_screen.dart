import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../../../domain/models/app_lock.dart';
import '../../../domain/models/officer_profile.dart';
import '../../../domain/models/performance.dart';
import '../../../routing/routes.dart';
import '../../core/formatters.dart';
import '../../core/themes/app_colors.dart';
import '../../core/themes/app_dimens.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/themes/app_tones.dart';
import '../../core/ui/gl_button.dart';
import '../../core/ui/gl_toast.dart';
import '../../core/ui/layout.dart';
import '../../core/ui/motion.dart';
import '../../core/ui/pressable.dart';
import '../../core/ui/progress.dart';
import '../../core/view_models/app_lock_viewmodel.dart';
import '../../core/view_models/devices_viewmodel.dart';
import '../../core/view_models/profile_viewmodel.dart';
import '../../core/view_models/sync_status_viewmodel.dart';
import '../view_models/profile_menu_viewmodel.dart';
import 'erase_data_sheet.dart';
import 'initials_avatar.dart';

class ProfileScreen extends ConsumerWidget {
  const ProfileScreen({super.key, required this.onSignOut});

  /// Opens the sheet that knows about unsent prices.
  final void Function(BuildContext context) onSignOut;

  Future<void> _refresh(BuildContext context, WidgetRef ref) async {
    final toasts = ToastHost.of(context);
    ref.invalidate(devicesViewModelProvider);
    final (problem, _) = await (
      ref.read(profileViewModelProvider.notifier).refresh(),
      ref.read(performanceViewModelProvider.notifier).refresh(),
    ).wait;
    if (problem != null) toasts.show(problem);
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final profile = ref.watch(profileViewModelProvider).value;
    final sections = [
      _Identity(profile),
      if (profile?.mayRecord ?? false) const _PerformanceSection(),
      _Menu(profile: profile, onSignOut: onSignOut),
    ];
    return SafeArea(
      bottom: false,
      child: ContentWidth(
        child: RefreshIndicator(
          color: context.colors.accent,
          backgroundColor: context.colors.surface,
          onRefresh: () => _refresh(context, ref),
          child: ListView(
            physics: const AlwaysScrollableScrollPhysics(),
            padding: const EdgeInsets.fromLTRB(
              AppDimens.screenPadding,
              AppDimens.space2,
              AppDimens.screenPadding,
              124,
            ),
            children: [
              for (final (index, section) in sections.indexed) ...[
                if (index > 0) const SizedBox(height: AppDimens.cardGap),
                RiseIn(index: index, child: section),
              ],
            ],
          ),
        ),
      ),
    );
  }
}

class _Identity extends StatelessWidget {
  const _Identity(this.profile);

  final OfficerProfile? profile;

  @override
  Widget build(BuildContext context) {
    final muted = context.textStyles.body.sized(13).colored(context.colors.textMuted);
    final profile = this.profile;
    final phone = profile?.localPhone ?? '';
    return GlCard(
      borderRadius: AppDimens.radiusLarge,
      shadow: AppDimens.heroShadow,
      child: Row(
        spacing: AppDimens.cardGap,
        children: [
          InitialsAvatar(profile?.initials ?? '', size: 60),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Semantics(
                  header: true,
                  child: Text(profile?.name ?? 'Profil', style: context.textStyles.pageTitle),
                ),
                if (profile == null)
                  Text('Data akun belum pernah dimuat.', style: muted)
                else ...[
                  Text(
                    [
                      profile.role,
                      if (profile.regencyName case final region?) formatRegion(region),
                    ].join(' · '),
                    style: muted,
                  ),
                  if (phone.isNotEmpty) Text('+62 ${formatLocalPhone(phone)}', style: muted),
                ],
              ],
            ),
          ),
          if (profile != null)
            GlIconButton(
              icon: LucideIcons.pencil,
              semanticLabel: 'Edit profil',
              onPressed: () => context.push(Routes.editProfile),
            ),
        ],
      ),
    );
  }
}

class _PerformanceSection extends ConsumerWidget {
  const _PerformanceSection();

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final performance = ref.watch(performanceViewModelProvider).value;
    final isOnline = ref.watch(syncStatusProvider.select((status) => status.isOnline));
    final styles = context.textStyles;
    Widget percent(String label, double? Function(Performance) read) {
      final value = performance == null ? null : read(performance);
      return _Figure(label: label, value: value == null ? null : '${value.round()}%', share: value);
    }

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: AppDimens.space2,
      children: [
        Row(
          children: [
            Expanded(
              child: Semantics(header: true, child: Text('Kinerja bulan ini', style: styles.sectionTitle)),
            ),
            if (performance != null) Text(formatMonth(performance.month), style: styles.caption),
          ],
        ),
        _pair(
          _Figure(
            label: 'Entri terkirim',
            value: performance == null ? null : formatNumber(performance.sentEntries),
          ),
          percent('Tugas selesai', (performance) => performance.completedTasksPercent),
        ),
        _pair(
          percent('Tepat waktu', (performance) => performance.onTimePercent),
          percent('Lolos validasi', (performance) => performance.acceptedEntriesPercent),
        ),
        if (performance != null && (performance.isFromCache || !isOnline))
          Text('Data per ${formatDateTime(performance.updatedAt)}', style: styles.caption),
      ],
    );
  }

  Widget _pair(Widget first, Widget second) => IntrinsicHeight(
    child: Row(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: AppDimens.space2,
      children: [
        Expanded(child: first),
        Expanded(child: second),
      ],
    ),
  );
}

class _Figure extends StatelessWidget {
  const _Figure({required this.label, required this.value, this.share});

  final String label;

  /// Null when there is nothing to count yet.
  final String? value;

  /// 0 to 100. Null without a goal to measure against.
  final double? share;

  @override
  Widget build(BuildContext context) {
    final value = this.value;
    return MergeSemantics(
      child: GlCard(
        borderRadius: AppDimens.radiusHeader,
        padding: const EdgeInsets.symmetric(horizontal: AppDimens.cardGap, vertical: AppDimens.space3),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: AppDimens.space1,
          children: [
            Text(label, style: context.textStyles.caption),
            value == null
                ? Text('Belum ada data', style: context.textStyles.body.medium)
                : Text(value, style: context.textStyles.screenTitle),
            if (share case final share?) ProgressBar(value: share / 100, height: 5),
          ],
        ),
      ),
    );
  }
}

class _Menu extends ConsumerWidget {
  const _Menu({required this.profile, required this.onSignOut});

  final OfficerProfile? profile;
  final void Function(BuildContext context) onSignOut;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final colors = context.colors;
    final tones = context.tones;
    final status = ref.watch(syncStatusProvider);
    final appLock = ref.watch(appLockViewModelProvider);
    final code = ref.watch(codeOfConductStatusProvider).value;
    final devices = ref.watch(devicesViewModelProvider).value;
    final waiting = status.queue.unsentCount;
    (String, Color) switchNote(bool isOn, Color off) => isOn ? ('Aktif', tones.success.ink) : ('Mati', off);
    void open(String route) => context.push(route);
    return GlListCard(
      borderRadius: AppDimens.radiusCard,
      children: [
        _MenuRow(icon: LucideIcons.lock, label: 'Kata sandi', onPressed: () => open(Routes.changePassword)),
        _MenuRow(
          icon: LucideIcons.shieldCheck,
          label: 'Verifikasi 2 langkah',
          note: switch (profile) {
            final profile? => switchNote(profile.isTwoFactorOn, tones.danger.ink),
            null => null,
          },
          onPressed: () => open(Routes.twoFactor),
        ),
        _MenuRow(
          icon: LucideIcons.fingerprintPattern,
          label: 'Kunci sidik jari',
          note: switchNote(appLock.isActive && appLock.deviceLock != DeviceLock.none, colors.textMuted),
          onPressed: () => open(Routes.appLock),
        ),
        _MenuRow(
          icon: LucideIcons.smartphone,
          label: 'Perangkat & sesi',
          note: status.isOnline && devices != null ? ('${devices.length} aktif', colors.textMuted) : null,
          onPressed: () => open(Routes.devices),
        ),
        _MenuRow(
          icon: LucideIcons.clock,
          label: 'Riwayat login & aktivitas',
          onPressed: () => open(Routes.signInHistory),
        ),
        if (profile?.mayRecord ?? true)
          _MenuRow(
            icon: LucideIcons.fileText,
            label: 'Kode etik pencacah',
            note: switch (code) {
              null => null,
              final code when code.isAccepted => ('${code.version} ✓', tones.success.ink),
              _ => ('Belum', tones.warning.ink),
            },
            onPressed: () async {
              await context.push(Routes.codeOfConduct);
              ref.invalidate(codeOfConductStatusProvider);
            },
          ),
        _MenuRow(
          icon: LucideIcons.refreshCw,
          label: 'Pusat sinkronisasi',
          note: waiting == 0 ? null : ('$waiting antre', tones.warning.ink),
          onPressed: () => open(Routes.sync),
        ),
        _MenuRow(
          icon: LucideIcons.trash2,
          label: 'Hapus data di ponsel ini',
          isDanger: true,
          onPressed: () => showEraseDataSheet(context),
        ),
        _MenuRow(
          icon: LucideIcons.logOut,
          label: 'Keluar',
          isDanger: true,
          onPressed: () => onSignOut(context),
        ),
      ],
    );
  }
}

class _MenuRow extends StatelessWidget {
  const _MenuRow({
    required this.icon,
    required this.label,
    required this.onPressed,
    this.note,
    this.isDanger = false,
  });

  final IconData icon;
  final String label;
  final VoidCallback onPressed;
  final (String, Color)? note;
  final bool isDanger;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final tone = isDanger ? context.tones.danger : context.tones.accent;
    final note = this.note;
    return Pressable(
      onPressed: onPressed,
      semanticLabel: note == null ? label : '$label, ${note.$1.replaceFirst(' ✓', ', disetujui')}',
      child: Container(
        constraints: const BoxConstraints(minHeight: 50),
        padding: const EdgeInsets.symmetric(horizontal: AppDimens.cardGap, vertical: 9),
        child: Row(
          children: [
            Container(
              width: 32,
              height: 32,
              decoration: BoxDecoration(color: tone.soft, borderRadius: AppDimens.radiusSmall),
              child: Icon(icon, size: 17, color: tone.ink),
            ),
            const SizedBox(width: AppDimens.space3),
            Expanded(
              child: Text(
                label,
                style: context.textStyles.body.medium.colored(isDanger ? tone.ink : colors.text),
              ),
            ),
            if (note != null) Text(note.$1, style: context.textStyles.caption.medium.colored(note.$2)),
            const SizedBox(width: AppDimens.space2),
            Icon(LucideIcons.chevronRight, size: 16, color: colors.textMuted),
          ],
        ),
      ),
    );
  }
}

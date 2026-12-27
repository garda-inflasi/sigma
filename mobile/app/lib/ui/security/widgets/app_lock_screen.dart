import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../../../domain/models/app_lock.dart';
import '../../core/themes/app_colors.dart';
import '../../core/themes/app_dimens.dart';
import '../../core/themes/app_motion.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/themes/app_tones.dart';
import '../../core/ui/choices.dart';
import '../../core/ui/gl_button.dart';
import '../../core/ui/gl_toast.dart';
import '../../core/ui/layout.dart';
import '../../core/ui/page_header.dart';
import '../../core/ui/pressable.dart';
import '../../core/view_models/app_lock_viewmodel.dart';

class AppLockScreen extends ConsumerStatefulWidget {
  const AppLockScreen({super.key});

  @override
  ConsumerState<AppLockScreen> createState() => _AppLockScreenState();
}

class _AppLockScreenState extends ConsumerState<AppLockScreen> {
  static const _delays = [
    (LockDelay.immediately, 'Saat aplikasi ditutup'),
    (LockDelay.oneMinute, 'Setelah 1 menit di latar belakang'),
    (LockDelay.fiveMinutes, 'Setelah 5 menit di latar belakang'),
  ];

  AppLockViewModel get _viewModel => ref.read(appLockViewModelProvider.notifier);

  @override
  void initState() {
    super.initState();
    Future.microtask(() => mounted ? _viewModel.refresh() : null);
  }

  Future<void> _setOn(bool isOn) async {
    final toasts = ToastHost.of(context);
    final problem = await _viewModel.setOn(isOn: isOn);
    if (problem != null) return toasts.show(problem, kind: ToastKind.error);
    if (!mounted || ref.read(appLockViewModelProvider).settings.isOn != isOn) return;
    toasts.show(
      isOn ? 'Kunci biometrik aktif' : 'Kunci biometrik dimatikan',
      kind: isOn ? ToastKind.success : ToastKind.dark,
    );
  }

  @override
  Widget build(BuildContext context) {
    final state = ref.watch(appLockViewModelProvider);
    final styles = context.textStyles;
    final accent = context.tones.accent;
    final hasDeviceLock = state.deviceLock != DeviceLock.none;
    Widget fading(Widget child) => AnimatedOpacity(
      duration: AppMotion.of(context).colorChange,
      opacity: state.isActive ? 1 : 0.45,
      child: child,
    );
    return PushedPage(
      title: 'Kunci sidik jari',
      children: [
        fading(
          Center(
            child: Container(
              width: 112,
              height: 112,
              margin: const EdgeInsets.only(top: AppDimens.space2),
              decoration: BoxDecoration(
                color: accent.soft,
                borderRadius: AppDimens.radiusHero,
                border: Border.all(color: accent.border),
              ),
              child: Icon(LucideIcons.fingerprintPattern, size: 48, color: context.colors.accent),
            ),
          ),
        ),
        Column(
          spacing: AppDimens.space2,
          children: [
            Text('Buka aplikasi lebih cepat', textAlign: TextAlign.center, style: styles.sheetTitle),
            Text(
              'Pakai sidik jari atau Face ID, tanpa mengetik ulang kata sandi.',
              textAlign: TextAlign.center,
              style: styles.body.colored(context.colors.textMedium),
            ),
          ],
        ),
        GlListCard(
          children: [
            GlSwitchRow(
              title: 'Kunci dengan biometrik',
              description: state.isHoldingPrices && hasDeviceLock
                  ? 'Tidak bisa dimatikan selama masih ada entri di HP'
                  : switch (state.deviceLock) {
                      DeviceLock.biometric => 'Sidik jari terdaftar di HP ini',
                      DeviceLock.pin => 'Belum ada sidik jari di HP ini · memakai PIN HP',
                      DeviceLock.none => 'HP ini belum memakai PIN atau sidik jari',
                    },
              isOn: state.isActive,
              onChanged: hasDeviceLock && !state.isHoldingPrices ? _setOn : null,
            ),
          ],
        ),
        if (state.deviceLock != DeviceLock.biometric)
          GlCard(
            shadow: const [],
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              spacing: AppDimens.space3,
              children: [
                Text(
                  hasDeviceLock
                      ? 'Tambahkan sidik jari di pengaturan HP supaya aplikasi terbuka lebih cepat.'
                      : 'Kunci aplikasi membutuhkan PIN, pola, atau sidik jari di HP. '
                            'Anda tetap bisa mencatat harga tanpa itu.',
                  style: styles.body.sized(13).colored(context.colors.textMedium),
                ),
                GlButton(
                  label: 'Buka pengaturan HP',
                  variant: GlButtonVariant.secondary,
                  size: GlButtonSize.medium,
                  onPressed: _viewModel.openSecuritySettings,
                ),
              ],
            ),
          ),
        fading(
          GlCard(
            padding: const EdgeInsets.symmetric(vertical: AppDimens.space3),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Padding(
                  padding: const EdgeInsets.symmetric(horizontal: AppDimens.space4),
                  child: Text('Kunci otomatis setelah', style: styles.sectionTitle),
                ),
                for (final (delay, label) in _delays)
                  Pressable(
                    isSelected: state.settings.delay == delay,
                    onPressed: state.isActive ? () => _viewModel.setDelay(delay) : null,
                    child: Padding(
                      padding: const EdgeInsets.symmetric(horizontal: AppDimens.space4),
                      child: Row(
                        spacing: AppDimens.space3,
                        children: [
                          GlRadio(isSelected: state.settings.delay == delay),
                          Expanded(child: Text(label, style: styles.body)),
                        ],
                      ),
                    ),
                  ),
              ],
            ),
          ),
        ),
        NoticeBox(
          tone: context.tones.neutral,
          icon: LucideIcons.lock,
          child: Text(
            'Sidik jari diperiksa oleh sistem HP. Garda Lapangan tidak menyimpan atau mengirim data '
            'biometrik. Gagal 3 kali, pakai PIN HP.',
            style: styles.body.sized(13).colored(context.colors.textMedium),
          ),
        ),
      ],
    );
  }
}

import 'package:clock/clock.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../../../domain/models/account_activity.dart';
import '../../../domain/models/app_failure.dart';
import '../../core/formatters.dart';
import '../../core/themes/app_colors.dart';
import '../../core/themes/app_dimens.dart';
import '../../core/themes/app_motion.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/themes/app_tones.dart';
import '../../core/ui/gl_button.dart';
import '../../core/ui/gl_toast.dart';
import '../../core/ui/layout.dart';
import '../../core/ui/page_header.dart';
import '../../core/ui/pills.dart';
import '../../core/ui/states.dart';
import '../../core/view_models/devices_viewmodel.dart';
import '../../core/view_models/sync_status_viewmodel.dart';

class DevicesScreen extends ConsumerStatefulWidget {
  const DevicesScreen({super.key});

  @override
  ConsumerState<DevicesScreen> createState() => _DevicesScreenState();
}

class _DevicesScreenState extends ConsumerState<DevicesScreen> {
  static const _all = 'all';

  /// Session that is being signed out, or [_all].
  String? _busy;

  /// Signed out by the server; the row slides away.
  String? _leaving;

  DevicesViewModel get _viewModel => ref.read(devicesViewModelProvider.notifier);

  @override
  void initState() {
    super.initState();
    Future.microtask(() => mounted ? _viewModel.reload() : null);
  }

  Future<void> _revoke(DeviceSession session) async {
    final toasts = ToastHost.of(context);
    final slide = AppMotion.of(context).colorChange;
    setState(() => _busy = session.id);
    final problem = await _viewModel.revoke(session);
    if (problem != null) {
      if (mounted) setState(() => _busy = null);
      return toasts.show(problem, kind: ToastKind.error);
    }
    if (mounted) {
      setState(() {
        _busy = null;
        _leaving = session.id;
      });
    }
    toasts.show('Sesi ${session.deviceName} dicabut', kind: ToastKind.success);
    await Future<void>.delayed(slide);
    if (!mounted) return;
    _viewModel.forget(session);
    setState(() => _leaving = null);
  }

  Future<void> _revokeOthers() async {
    final toasts = ToastHost.of(context);
    setState(() => _busy = _all);
    final problem = await _viewModel.revokeOthers();
    if (mounted) setState(() => _busy = null);
    toasts.show(
      problem ?? 'Semua perangkat lain telah keluar',
      kind: problem == null ? ToastKind.success : ToastKind.error,
    );
  }

  @override
  Widget build(BuildContext context) {
    final loaded = ref.watch(devicesViewModelProvider);
    final sessions = loaded.value;
    final isOnline = ref.watch(syncStatusProvider.select((status) => status.isOnline));
    final others = [
      for (final session in sessions ?? const <DeviceSession>[])
        if (!session.isThisDevice) session,
    ];
    final canRevoke = isOnline && _busy == null;
    final error = loaded.isLoading ? null : loaded.error;
    return PushedPage(
      title: 'Perangkat & sesi',
      footer: sessions == null
          ? null
          : GlButton(
              label: others.isEmpty ? 'Tidak ada sesi lain' : 'Keluar dari semua perangkat lain',
              variant: GlButtonVariant.danger,
              leading: others.isEmpty ? null : const Icon(LucideIcons.logOut),
              isBusy: _busy == _all,
              isEnabled: others.isNotEmpty && canRevoke,
              onPressed: others.isNotEmpty && canRevoke ? _revokeOthers : null,
            ),
      children: [
        if (sessions == null)
          error == null
              ? const LoadingCards()
              : ErrorCard(
                  message: error is AppFailure
                      ? (error.isOffline ? 'Daftar perangkat butuh sinyal.' : error.message)
                      : 'Daftar perangkat tidak bisa dimuat.',
                  requestId: error is AppFailure ? error.requestId : null,
                  onRetry: _viewModel.reload,
                )
        else ...[
          for (final session in sessions)
            if (session.isThisDevice) _ThisDevice(session),
          Row(
            children: [
              Expanded(
                child: Semantics(
                  header: true,
                  child: Text('Sesi lain', style: context.textStyles.sectionTitle),
                ),
              ),
              if (others.isNotEmpty) Text('${others.length} perangkat', style: context.textStyles.caption),
            ],
          ),
          if (others.isEmpty)
            const EmptyState(title: 'Hanya perangkat ini yang masuk.')
          else
            GlListCard(
              children: [
                for (final session in others)
                  AnimatedSlide(
                    key: ValueKey(session.id),
                    duration: AppMotion.of(context).colorChange,
                    offset: _leaving == session.id ? const Offset(0.1, 0) : Offset.zero,
                    child: AnimatedOpacity(
                      duration: AppMotion.of(context).colorChange,
                      opacity: _leaving == session.id ? 0 : 1,
                      child: _OtherDevice(
                        session,
                        isBusy: _busy == session.id,
                        onRevoke: canRevoke ? () => _revoke(session) : null,
                      ),
                    ),
                  ),
              ],
            ),
          Text(
            'Lokasi adalah perkiraan dari alamat IP. Cabut sesi yang tidak Anda kenali, lalu ganti kata sandi.',
            style: context.textStyles.caption,
          ),
        ],
      ],
    );
  }
}

String _appOf(DeviceSession session) {
  final app = [?session.appName, ?session.appVersion].join(' ');
  return [if (app.isNotEmpty) app, ?session.operatingSystem].join(' · ');
}

class _ThisDevice extends StatelessWidget {
  const _ThisDevice(this.session);

  final DeviceSession session;

  @override
  Widget build(BuildContext context) {
    final colors = context.colors;
    final styles = context.textStyles;
    final app = _appOf(session);
    return DecoratedBox(
      decoration: BoxDecoration(
        borderRadius: AppDimens.radiusCard,
        boxShadow: [BoxShadow(color: colors.focusRing, spreadRadius: 4)],
      ),
      child: GlCard(
        borderColor: colors.accent,
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: AppDimens.cardGap,
          children: [
            _DeviceIcon(session, size: 48, isAccent: true),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                spacing: 2,
                children: [
                  Text('Perangkat ini', style: styles.caption.semiBold.colored(colors.accentInk)),
                  Text(session.deviceName, style: styles.cardTitle),
                  if (app.isNotEmpty) Text(app, style: styles.caption),
                  Wrap(
                    crossAxisAlignment: WrapCrossAlignment.center,
                    spacing: AppDimens.space2,
                    runSpacing: AppDimens.space1,
                    children: [
                      if (session.city case final city?) Text(city, style: styles.caption),
                      StatusPill(label: 'Aktif sekarang', tone: context.tones.success, height: 24),
                    ],
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _OtherDevice extends StatelessWidget {
  const _OtherDevice(this.session, {required this.isBusy, required this.onRevoke});

  final DeviceSession session;
  final bool isBusy;
  final VoidCallback? onRevoke;

  @override
  Widget build(BuildContext context) {
    final styles = context.textStyles;
    final app = _appOf(session);
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: AppDimens.space4, vertical: AppDimens.space3),
      child: Row(
        spacing: AppDimens.space3,
        children: [
          _DeviceIcon(session, size: 40),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(session.deviceName, style: styles.body.medium),
                if (app.isNotEmpty) Text(app, style: styles.caption),
                Wrap(
                  crossAxisAlignment: WrapCrossAlignment.center,
                  spacing: AppDimens.space2,
                  runSpacing: AppDimens.space1,
                  children: [
                    Text(
                      [?session.city, formatAgo(session.lastActiveAt, clock.now())].join(' · '),
                      style: styles.caption,
                    ),
                    if (session.isNewLocation)
                      StatusPill(label: 'Lokasi baru', tone: context.tones.warning, height: 22),
                  ],
                ),
              ],
            ),
          ),
          GlButton(
            label: 'Cabut',
            semanticLabel: 'Cabut sesi ${session.deviceName}',
            variant: GlButtonVariant.danger,
            size: GlButtonSize.compact,
            isExpanded: false,
            isBusy: isBusy,
            isEnabled: isBusy || onRevoke != null,
            onPressed: onRevoke,
          ),
        ],
      ),
    );
  }
}

class _DeviceIcon extends StatelessWidget {
  const _DeviceIcon(this.session, {required this.size, this.isAccent = false});

  final DeviceSession session;
  final double size;
  final bool isAccent;

  @override
  Widget build(BuildContext context) {
    final tone = isAccent ? context.tones.accent : context.tones.neutral;
    return Container(
      width: size,
      height: size,
      decoration: BoxDecoration(color: tone.soft, borderRadius: AppDimens.radiusField),
      child: Icon(
        session.isWeb ? LucideIcons.monitor : LucideIcons.smartphone,
        size: size / 2,
        color: tone.ink,
      ),
    );
  }
}

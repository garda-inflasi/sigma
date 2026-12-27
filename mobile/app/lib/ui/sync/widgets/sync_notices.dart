import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../domain/models/sync_overview.dart';
import '../../core/themes/app_motion.dart';
import '../../core/ui/gl_toast.dart';
import '../../core/view_models/sync_status_viewmodel.dart';
import '../view_models/sync_viewmodel.dart';

/// Wraps everything that needs a session: sends when the app opens or the signal returns, and says so.
class SyncNotices extends ConsumerStatefulWidget {
  const SyncNotices({super.key, required this.child});

  final Widget child;

  @override
  ConsumerState<SyncNotices> createState() => _SyncNoticesState();
}

class _SyncNoticesState extends ConsumerState<SyncNotices> {
  late final AppLifecycleListener _lifecycle;

  /// Null until the network is known: how the app starts is no news.
  bool? _announcedOnline;
  Timer? _quiet;
  Timer? _sync;

  @override
  void initState() {
    super.initState();
    _onConnection();
    _lifecycle = AppLifecycleListener(onResume: () => _syncOnItsOwn(SyncTrigger.automatic));
    Future.microtask(() async {
      if (!mounted) return;
      await ref.read(syncViewModelProvider.notifier).prepare();
      await _syncOnItsOwn(SyncTrigger.automatic);
    });
  }

  @override
  void dispose() {
    _lifecycle.dispose();
    _quiet?.cancel();
    _sync?.cancel();
    super.dispose();
  }

  Future<void> _syncOnItsOwn(SyncTrigger trigger) async {
    if (!mounted) return;
    final toasts = ToastHost.of(context);
    final message = await ref.read(syncViewModelProvider.notifier).syncOnItsOwn(trigger);
    if (message == null || !mounted) return;
    toasts.show(message.text, kind: message.isSuccess ? ToastKind.success : ToastKind.dark);
  }

  /// A signal that comes and goes is announced once, with how it ended.
  void _onConnection() {
    final status = ref.read(syncStatusProvider);
    if (!status.isNetworkKnown || (_quiet?.isActive ?? false)) return;
    _announcedOnline ??= status.isOnline;
    if (status.isOnline == _announcedOnline) return;
    _announcedOnline = status.isOnline;
    _quiet = Timer(AppMotion.signalToastInterval, () {
      if (mounted) _onConnection();
    });
    final toasts = ToastHost.of(context);
    _sync?.cancel();
    if (!status.isOnline) return toasts.show('Mode offline · input tetap bisa dilakukan');
    if (!status.queue.hasWork || !status.queue.isAutomatic) return toasts.show('Kembali online');
    toasts.show('Sinyal kembali · sinkron otomatis berjalan', kind: ToastKind.accent);
    _sync = Timer(AppMotion.syncAfterSignalDelay, () => _syncOnItsOwn(SyncTrigger.signalRestored));
  }

  @override
  Widget build(BuildContext context) {
    ref.listen(
      syncStatusProvider.select((status) => (status.isNetworkKnown, status.isOnline)),
      (_, _) => _onConnection(),
    );
    ref.listen(
      syncStatusProvider.select(
        (status) => status.queue.isAcceptanceRequired && status.queue.unsentCount > 0,
      ),
      (_, isHeldBack) {
        if (!isHeldBack) return;
        ToastHost.of(
          context,
        ).show('Ada kode etik baru. Setujui dulu supaya harga bisa dikirim.', kind: ToastKind.error);
      },
    );
    return widget.child;
  }
}

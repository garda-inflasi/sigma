import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/ui/gl_toast.dart';
import '../view_models/session_notices_viewmodel.dart';

/// Tells the officer why they were signed out, on whichever screen that happens.
class SessionNotices extends ConsumerWidget {
  const SessionNotices({super.key, required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    ref.listen(sessionNoticesProvider, (_, notice) {
      final message = switch (notice.value) {
        SessionNotice.ended => 'Sesi berakhir. Silakan masuk lagi. Harga yang belum terkirim tetap aman.',
        SessionNotice.localDataLost =>
          'Data lama di HP ini tidak bisa dibuka lagi. Periksa harga yang belum terkirim.',
        null => null,
      };
      if (message != null) ToastHost.of(context).show(message, kind: ToastKind.error);
    });
    return child;
  }
}

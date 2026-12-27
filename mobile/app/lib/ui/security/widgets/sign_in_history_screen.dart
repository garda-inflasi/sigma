import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

import '../../../domain/models/account_activity.dart';
import '../../../routing/routes.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/themes/app_tones.dart';
import '../../core/ui/choices.dart';
import '../../core/ui/layout.dart';
import '../../core/ui/page_header.dart';
import '../../core/ui/pressable.dart';
import '../view_models/sign_in_history_viewmodel.dart';
import 'activity_screen.dart';
import 'paged_timeline.dart';

class SignInHistoryScreen extends StatefulWidget {
  const SignInHistoryScreen({super.key});

  @override
  State<SignInHistoryScreen> createState() => _SignInHistoryScreenState();
}

class _SignInHistoryScreenState extends State<SignInHistoryScreen> {
  int _selected = 0;

  @override
  Widget build(BuildContext context) {
    final tone = context.tones.warning;
    final style = context.textStyles.body.sized(13).colored(tone.ink);
    return PushedPage(
      title: _selected == 0 ? 'Riwayat login' : 'Aktivitas',
      footer: Pressable(
        onPressed: () => context.push(Routes.devices),
        child: NoticeBox(
          tone: tone,
          icon: LucideIcons.triangleAlert,
          child: Text.rich(
            TextSpan(
              text: 'Ada yang tidak Anda kenali? ',
              children: [TextSpan(text: 'Cabut sesi lain', style: style.semiBold)],
            ),
            style: style,
          ),
        ),
      ),
      children: [
        GlSegmented(
          labels: const ['Login', 'Aktivitas'],
          selectedIndex: _selected,
          onSelected: (index) => setState(() => _selected = index),
        ),
        _selected == 0 ? const _SignIns() : const ActivityScreen(),
      ],
    );
  }
}

class _SignIns extends ConsumerWidget {
  const _SignIns();

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final viewModel = ref.read(signInHistoryViewModelProvider.notifier);
    final tones = context.tones;
    return PagedTimeline(
      list: ref.watch(signInHistoryViewModelProvider),
      describe: (event) {
        final (title, tone) = switch (event.kind) {
          SignInEventKind.signedIn => ('Masuk berhasil', tones.success),
          SignInEventKind.failed => ('Gagal masuk', tones.danger),
          SignInEventKind.signedOut => ('Keluar', tones.neutral),
          SignInEventKind.refreshed => ('Token diperbarui otomatis', tones.neutral),
        };
        final method = switch (event.method) {
          SignInMethod.password => 'kata sandi',
          SignInMethod.google => 'Google',
          null => null,
        };
        return (
          title: title,
          detail: [?event.deviceName, ?event.city, ?method].join(' · '),
          time: event.happenedAt,
          tone: tone,
          isAlarming: event.kind == SignInEventKind.failed,
        );
      },
      onRetry: viewModel.reload,
      onLoadMore: viewModel.loadMore,
    );
  }
}

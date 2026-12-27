import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/themes/app_tones.dart';
import '../view_models/activity_viewmodel.dart';
import 'paged_timeline.dart';

/// "Aktivitas", the second half of `SignInHistoryScreen`. The sentences come from the server as they are.
class ActivityScreen extends ConsumerWidget {
  const ActivityScreen({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final viewModel = ref.read(activityViewModelProvider.notifier);
    return PagedTimeline(
      list: ref.watch(activityViewModelProvider),
      describe: (activity) => (
        title: activity.summary,
        detail: null,
        time: activity.happenedAt,
        tone: context.tones.neutral,
        isAlarming: false,
      ),
      onRetry: viewModel.reload,
      onLoadMore: viewModel.loadMore,
    );
  }
}

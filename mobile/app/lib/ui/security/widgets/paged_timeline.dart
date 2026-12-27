import 'package:clock/clock.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../domain/models/app_failure.dart';
import '../../core/formatters.dart';
import '../../core/themes/app_dimens.dart';
import '../../core/themes/app_text_styles.dart';
import '../../core/themes/app_tones.dart';
import '../../core/ui/layout.dart';
import '../../core/ui/states.dart';
import '../../core/ui/text_link.dart';
import '../view_models/paged_viewmodel.dart';

typedef TimelineEvent = ({String title, String? detail, DateTime time, Tone tone, bool isAlarming});

/// Events of the account in one card per day, newest first.
class PagedTimeline<T> extends StatelessWidget {
  const PagedTimeline({
    super.key,
    required this.list,
    required this.describe,
    required this.onRetry,
    required this.onLoadMore,
  });

  final AsyncValue<PagedList<T>> list;
  final TimelineEvent Function(T item) describe;
  final VoidCallback onRetry;
  final VoidCallback onLoadMore;

  @override
  Widget build(BuildContext context) {
    final loaded = list.value;
    if (loaded == null) {
      final error = list.isLoading ? null : list.error;
      return error == null
          ? const LoadingCards()
          : ErrorCard(
              message: error is AppFailure
                  ? (error.isOffline ? 'Riwayat ini butuh sinyal.' : error.message)
                  : 'Riwayat tidak bisa dimuat.',
              requestId: error is AppFailure ? error.requestId : null,
              onRetry: onRetry,
            );
    }
    if (loaded.items.isEmpty) return const EmptyState(title: 'Belum ada catatan.');
    final now = clock.now();
    final days = <String, List<TimelineEvent>>{};
    for (final item in loaded.items) {
      final event = describe(item);
      days.putIfAbsent(formatDayHeading(event.time, now), () => []).add(event);
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: AppDimens.space2,
      children: [
        for (final MapEntry(key: day, value: events) in days.entries) ...[
          DayHeading(day),
          GlCard(
            child: Column(
              spacing: AppDimens.cardGap,
              children: [for (final event in events) _EventRow(event)],
            ),
          ),
        ],
        if (loaded.isLoadingMore)
          const LoadingCards(count: 1)
        else if (loaded.hasMore) ...[
          if (loaded.problem case final problem?)
            Text(problem, textAlign: TextAlign.center, style: context.textStyles.caption),
          Center(
            child: TextLink(label: 'Muat lagi', onPressed: onLoadMore),
          ),
        ],
      ],
    );
  }
}

class _EventRow extends StatelessWidget {
  const _EventRow(this.event);

  final TimelineEvent event;

  @override
  Widget build(BuildContext context) {
    final detail = event.detail;
    final title = context.textStyles.body.medium;
    return MergeSemantics(
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: AppDimens.space3,
        children: [
          Container(
            width: 10,
            height: 10,
            margin: const EdgeInsets.only(top: 5, left: 3),
            decoration: BoxDecoration(
              color: event.tone.dot,
              shape: BoxShape.circle,
              boxShadow: [BoxShadow(color: event.tone.border, spreadRadius: 3)],
            ),
          ),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(event.title, style: event.isAlarming ? title.colored(event.tone.ink) : title),
                if (detail != null && detail.isNotEmpty) Text(detail, style: context.textStyles.caption),
              ],
            ),
          ),
          Text(formatTime(event.time), style: context.textStyles.caption),
        ],
      ),
    );
  }
}

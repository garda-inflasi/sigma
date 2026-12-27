import 'package:clock/clock.dart';
import 'package:flutter/widgets.dart';

import '../../../domain/models/price_entry.dart';
import '../../../domain/models/task.dart';
import '../../core/formatters.dart';
import '../../core/themes/app_tones.dart';

/// Words and colours of a task, the same on its card and in its sheet.
extension TaskLabels on FieldTask {
  String get statusLabel => switch (status) {
    TaskStatus.notStarted => 'Belum',
    TaskStatus.inProgress => 'Berjalan',
    TaskStatus.overdue => 'Terlambat',
    TaskStatus.completed => 'Selesai',
  };

  Tone tone(BuildContext context) => switch (status) {
    TaskStatus.notStarted => context.tones.neutral,
    TaskStatus.inProgress => context.tones.accent,
    TaskStatus.overdue => context.tones.danger,
    TaskStatus.completed => context.tones.success,
  };

  /// In WIB, with the day unless it is today.
  String get dueTime => formatMoment(dueAt, clock.now());

  String get dueLabel => switch (status) {
    TaskStatus.completed => 'Tuntas',
    TaskStatus.overdue => 'Lewat tenggat $dueTime',
    TaskStatus.notStarted || TaskStatus.inProgress => 'Tenggat $dueTime',
  };

  String get priceTypeLabel => switch (priceType) {
    PriceType.retail => 'eceran',
    PriceType.producer => 'produsen',
  };
}

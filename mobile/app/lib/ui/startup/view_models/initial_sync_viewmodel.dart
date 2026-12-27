import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../data/repositories/code_of_conduct/code_of_conduct_repository.dart';
import '../../../data/repositories/reference_data/reference_data_repository.dart';
import '../../../data/repositories/tasks/task_repository.dart';
import '../../../domain/models/app_failure.dart';
import 'startup_viewmodel.dart';

class InitialSyncState {
  const InitialSyncState({this.completedSteps = 0, this.failure});

  static const stepCount = 3;

  final int completedSteps;
  final AppFailure? failure;

  double get progress => completedSteps / stepCount;
}

final initialSyncViewModelProvider = NotifierProvider.autoDispose<InitialSyncViewModel, InitialSyncState>(
  InitialSyncViewModel.new,
);

/// First download on this phone. Every step is kept, so a lost signal only costs the step it hit.
class InitialSyncViewModel extends Notifier<InitialSyncState> {
  bool _isRunning = false;

  @override
  InitialSyncState build() {
    Future.microtask(start);
    return const InitialSyncState();
  }

  Future<void> start() async {
    if (_isRunning || !ref.mounted) return;
    _isRunning = true;
    // The reference data comes last: once it is there, the app counts as ready.
    final steps = <Future<Object?> Function()>[
      ref.read(taskRepositoryProvider).load,
      ref.read(codeOfConductRepositoryProvider).load,
      ref.read(referenceDataRepositoryProvider).load,
    ];
    state = InitialSyncState(completedSteps: state.completedSteps);
    try {
      while (state.completedSteps < steps.length) {
        try {
          await steps[state.completedSteps]();
        } on AppFailure catch (failure) {
          // Not every role records prices. That must not keep anybody from the start of the app.
          if (failure.code != 'TIDAK_BERIZIN') rethrow;
        }
        if (!ref.mounted) return;
        state = InitialSyncState(completedSteps: state.completedSteps + 1);
      }
      ref.read(startupViewModelProvider.notifier).finishInitialSync();
    } on AppFailure catch (failure) {
      if (ref.mounted) state = InitialSyncState(completedSteps: state.completedSteps, failure: failure);
    } finally {
      _isRunning = false;
    }
  }
}

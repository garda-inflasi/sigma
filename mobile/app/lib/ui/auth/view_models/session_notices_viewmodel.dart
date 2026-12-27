import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../data/repositories/auth/auth_repository.dart';
import '../../../domain/models/session_state.dart';

export '../../../domain/models/session_state.dart' show SessionNotice;

final sessionNoticesProvider = StreamProvider<SessionNotice>(
  (ref) => ref.watch(authRepositoryProvider).watchNotices(),
);

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../domain/models/account_activity.dart';
import '../../services/sdk/generated/api/sdk.dart';
import '../../services/sdk/sdk_converters.dart';
import '../../services/sdk/sdk_service.dart';

/// Where this account is signed in, and what happened to it. Everything here needs a signal.
abstract interface class SessionRepository {
  Future<List<DeviceSession>> loadSessions();

  Future<void> revoke(String sessionId);

  /// How many were signed out.
  Future<int> revokeOthers();

  Future<ListPage<SignInEvent>> loadSignInHistory({String? cursor});

  Future<ListPage<Activity>> loadActivity({String? cursor});
}

final sessionRepositoryProvider = Provider<SessionRepository>(
  (ref) => SdkSessionRepository(() => ref.read(sdkProvider.future)),
);

class SdkSessionRepository implements SessionRepository {
  const SdkSessionRepository(this._openSdk);

  final Future<Sdk> Function() _openSdk;

  @override
  Future<List<DeviceSession>> loadSessions() => guardSdk(() async {
    final sessions = await (await _openSdk()).loadSessions();
    return [for (final session in sessions) session.toDomain()];
  });

  @override
  Future<void> revoke(String sessionId) =>
      guardSdk(() async => (await _openSdk()).revokeSession(sessionId: sessionId));

  @override
  Future<int> revokeOthers() => guardSdk(() async => (await _openSdk()).revokeOtherSessions());

  @override
  Future<ListPage<SignInEvent>> loadSignInHistory({String? cursor}) =>
      guardSdk(() async => (await (await _openSdk()).loadSignInHistory(cursor: cursor)).toDomain());

  @override
  Future<ListPage<Activity>> loadActivity({String? cursor}) =>
      guardSdk(() async => (await (await _openSdk()).loadActivity(cursor: cursor)).toDomain());
}

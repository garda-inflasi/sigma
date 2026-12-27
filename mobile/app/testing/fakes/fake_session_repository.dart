import 'package:garda_lapangan/data/repositories/security/session_repository.dart';
import 'package:garda_lapangan/domain/models/account_activity.dart';
import 'package:garda_lapangan/domain/models/app_failure.dart';

import '../models/sample_data.dart';

class FakeSessionRepository implements SessionRepository {
  List<DeviceSession> sessions = SampleData.sessions();
  AppFailure? failure;
  final revoked = <String>[];
  final cursors = <String?>[];

  void _check() {
    if (failure case final failure?) throw failure;
  }

  @override
  Future<List<DeviceSession>> loadSessions() async {
    _check();
    return sessions;
  }

  @override
  Future<void> revoke(String sessionId) async {
    _check();
    revoked.add(sessionId);
  }

  @override
  Future<int> revokeOthers() async {
    _check();
    revoked.add('others');
    return sessions.length - 1;
  }

  @override
  Future<ListPage<SignInEvent>> loadSignInHistory({String? cursor}) async {
    _check();
    cursors.add(cursor);
    return cursor == null
        ? ListPage(SampleData.signIns(), nextCursor: 'next')
        : ListPage([SignInEvent(kind: SignInEventKind.signedOut, happenedAt: SampleData.yesterday(6, 0))]);
  }

  @override
  Future<ListPage<Activity>> loadActivity({String? cursor}) async {
    _check();
    return ListPage([Activity('Profil diperbarui', SampleData.today(7, 40))]);
  }
}

import 'dart:async';

import 'package:garda_lapangan/data/repositories/push/push_repository.dart';
import 'package:garda_lapangan/domain/models/app_notification.dart';

class FakePushRepository implements PushRepository {
  /// Tapped while the app was closed.
  AppNotification? first;
  final opened = StreamController<AppNotification>.broadcast();
  final received = StreamController<AppNotification>.broadcast();
  final calls = <String>[];
  bool shouldAsk = false;
  bool? answer;

  @override
  Stream<AppNotification> watchOpened() async* {
    if (first case final first?) yield first;
    yield* opened.stream;
  }

  @override
  Stream<AppNotification> watchReceived() => received.stream;
  @override
  Future<void> register() async => calls.add('register');
  @override
  Future<void> forget() async => calls.add('forget');
  @override
  Future<bool> shouldAskPermission() async => shouldAsk;

  @override
  Future<void> answerPermission({required bool isWanted}) async {
    shouldAsk = false;
    answer = isWanted;
  }
}

import 'dart:async';

import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:garda_lapangan/data/repositories/push/push_repository.dart';
import 'package:garda_lapangan/data/services/device/push_service.dart';
import 'package:garda_lapangan/data/services/device/token_vault_service.dart';
import 'package:garda_lapangan/data/services/sdk/generated/api/sdk.dart';

class _Push implements PushService {
  final tokens = StreamController<String>.broadcast();
  final messages = StreamController<PushMessage>.broadcast();
  final calls = <String>[];

  @override
  bool isConfigured = true;
  @override
  Future<String?> token() async => 'one';
  @override
  Stream<String> watchToken() => tokens.stream;
  @override
  Stream<PushMessage> watchReceived() => messages.stream;
  @override
  Stream<PushMessage> watchOpened() => const Stream.empty();
  @override
  Future<void> clearShown() async => calls.add('clear');
  @override
  Future<void> deleteToken() async => calls.add('delete');
  @override
  Future<bool> isAllowed() async => false;
  @override
  Future<void> requestPermission() async => calls.add('ask');
}

class _Sdk implements Sdk {
  final registered = <String>[];

  @override
  dynamic noSuchMethod(Invocation invocation) {
    expect(invocation.memberName, #registerPushToken);
    registered.add(invocation.namedArguments[#token] as String);
    return Future<void>.value();
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  late _Push push;
  late _Sdk sdk;
  late FirebasePushRepository repository;

  setUp(() {
    FlutterSecureStorage.setMockInitialValues({});
    push = _Push();
    sdk = _Sdk();
    repository = FirebasePushRepository(() async => sdk, push, const TokenVaultService());
  });

  test('a token is registered once, a new one replaces it, and none follows after signing out', () async {
    await repository.register();
    await repository.register();
    push.tokens.add('two');
    await pumpEventQueue();
    expect(sdk.registered, ['one', 'two']);
    await repository.forget();
    push.tokens.add('three');
    await pumpEventQueue();
    expect(sdk.registered, ['one', 'two']);
    expect(push.calls, ['clear', 'delete']);
  });

  test('the same event is shown once', () async {
    final shown = <String?>[];
    final watching = repository.watchReceived().listen((notification) => shown.add(notification.key));
    for (final key in ['a', 'a', 'b', 'a']) {
      push.messages.add((data: {'type': 'TUGAS_BARU', 'id': '1', 'kunci': key}, body: 'Ada tugas baru.'));
    }
    await pumpEventQueue();
    expect(shown, ['a', 'b']);
    await watching.cancel();
  });

  test('the officer is asked once, and a build without Firebase does nothing', () async {
    expect(await repository.shouldAskPermission(), isTrue);
    await repository.answerPermission(isWanted: false);
    expect(await repository.shouldAskPermission(), isFalse);
    expect(push.calls, isEmpty);

    push.isConfigured = false;
    await repository.register();
    await repository.forget();
    expect([...sdk.registered, ...push.calls], isEmpty);
  });
}

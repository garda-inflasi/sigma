import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../domain/models/code_of_conduct.dart';
import '../../services/sdk/generated/api/sdk.dart';
import '../../services/sdk/sdk_converters.dart';
import '../../services/sdk/sdk_service.dart';

/// Null everywhere means that no code of conduct is in force; prices are then accepted without one.
abstract interface class CodeOfConductRepository {
  Future<CodeOfConduct?> cached();

  Future<CodeOfConduct?> load();

  /// Works offline: it goes out before any price.
  Future<void> accept(String version);
}

final codeOfConductRepositoryProvider = Provider<CodeOfConductRepository>(
  (ref) => SdkCodeOfConductRepository(() => ref.read(sdkProvider.future)),
);

class SdkCodeOfConductRepository implements CodeOfConductRepository {
  const SdkCodeOfConductRepository(this._openSdk);

  final Future<Sdk> Function() _openSdk;

  @override
  Future<CodeOfConduct?> cached() =>
      guardSdk(() async => (await (await _openSdk()).cachedCodeOfConduct())?.toDomain());

  @override
  Future<CodeOfConduct?> load() =>
      guardSdk(() async => (await (await _openSdk()).loadCodeOfConduct())?.toDomain());

  @override
  Future<void> accept(String version) =>
      guardSdk(() async => (await _openSdk()).acceptCodeOfConduct(version: version));
}

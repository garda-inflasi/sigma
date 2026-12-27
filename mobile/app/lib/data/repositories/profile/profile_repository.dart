import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../domain/models/officer_profile.dart';
import '../../services/sdk/generated/api/sdk.dart';
import '../../services/sdk/sdk_converters.dart';
import '../../services/sdk/sdk_service.dart';

abstract interface class ProfileRepository {
  /// Null when it was never loaded.
  Future<OfficerProfile?> cached();

  /// Falls back to the cache without a signal.
  Future<OfficerProfile> load();

  /// [phone] is what follows +62, or empty.
  Future<OfficerProfile> update({required String name, required String phone});
}

final profileRepositoryProvider = Provider<ProfileRepository>(
  (ref) => SdkProfileRepository(() => ref.read(sdkProvider.future)),
);

class SdkProfileRepository implements ProfileRepository {
  const SdkProfileRepository(this._openSdk);

  final Future<Sdk> Function() _openSdk;

  @override
  Future<OfficerProfile?> cached() =>
      guardSdk(() async => (await (await _openSdk()).cachedProfile())?.toDomain());

  @override
  Future<OfficerProfile> load() => guardSdk(() async => (await (await _openSdk()).loadProfile()).toDomain());

  @override
  Future<OfficerProfile> update({required String name, required String phone}) =>
      guardSdk(() async => (await (await _openSdk()).updateProfile(name: name, phone: phone)).toDomain());
}

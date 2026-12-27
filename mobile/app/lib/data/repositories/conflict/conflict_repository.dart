import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../services/sdk/generated/api/sdk.dart';
import '../../services/sdk/sdk_service.dart';

/// Conflicts themselves are part of the queue; changing the price goes through Input.
abstract interface class ConflictRepository {
  /// Keeps the price and explains to the validator why it differs. Works offline.
  Future<void> addNote(String localId, String note);
}

final conflictRepositoryProvider = Provider<ConflictRepository>(
  (ref) => SdkConflictRepository(() => ref.read(sdkProvider.future)),
);

class SdkConflictRepository implements ConflictRepository {
  const SdkConflictRepository(this._openSdk);

  final Future<Sdk> Function() _openSdk;

  @override
  Future<void> addNote(String localId, String note) =>
      guardSdk(() async => (await _openSdk()).addConflictNote(localId: localId, note: note));
}

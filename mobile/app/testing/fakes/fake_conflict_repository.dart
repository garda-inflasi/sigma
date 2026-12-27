import 'package:garda_lapangan/data/repositories/conflict/conflict_repository.dart';

class FakeConflictRepository implements ConflictRepository {
  FakeConflictRepository(this._onNote);

  final void Function(String localId) _onNote;
  final notes = <(String, String)>[];

  @override
  Future<void> addNote(String localId, String note) async {
    notes.add((localId, note));
    _onNote(localId);
  }
}

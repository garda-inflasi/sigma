enum NotificationKind {
  newTask('TUGAS_BARU'),
  taskDue('TUGAS_TENGGAT'),
  priceRejected('HARGA_DITOLAK'),
  priceConflict('HARGA_KONFLIK'),
  newCodeOfConduct('KODE_ETIK_BARU');

  const NotificationKind(this.code);

  /// Name of the server.
  final String code;
}

/// One message of the server. It only says what happened; the details are loaded with the session of the officer.
class AppNotification {
  const AppNotification({this.kind, this.targetId, this.key, this.message});

  /// Anything that does not look right is left out, so a strange message only opens the start.
  factory AppNotification.fromMessage(Map<String, Object?> data, {String? message}) {
    final id = data['id'];
    final key = data['kunci'];
    return AppNotification(
      kind: NotificationKind.values.where((kind) => kind.code == data['type']).firstOrNull,
      targetId: id is String && _identifier.hasMatch(id) ? id : null,
      key: key is String && _identifier.hasMatch(key) ? key : null,
      message: message,
    );
  }

  static final _identifier = RegExp(r'^[A-Za-z0-9._-]{1,64}$');

  /// Null for a kind this version does not know.
  final NotificationKind? kind;

  /// Of the task or price.
  final String? targetId;

  /// The same event always has the same key.
  final String? key;

  /// Sentence of the server. Never has a price, name or market.
  final String? message;
}

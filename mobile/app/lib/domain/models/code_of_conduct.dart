class CodeOfConductPoint {
  const CodeOfConductPoint(this.text, {this.title});

  final String? title;
  final String text;
}

class CodeOfConduct {
  const CodeOfConduct({required this.version, required this.title, required this.points, this.acceptedAt});

  final String version;
  final String title;
  final List<CodeOfConductPoint> points;

  /// Null while this version is not accepted.
  final DateTime? acceptedAt;

  bool get isAccepted => acceptedAt != null;
}

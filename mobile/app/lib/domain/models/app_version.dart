class AppVersion {
  const AppVersion({required this.isUpdateRequired, this.storeUrl});

  final bool isUpdateRequired;

  /// Null while the app is not in the store.
  final String? storeUrl;
}

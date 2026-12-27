class AppVersion {
  const AppVersion({this.isUpdateRequired = false, this.offeredVersion, this.storeUrl, this.message});

  /// Blocks every other screen.
  final bool isUpdateRequired;

  /// A newer version that was not postponed yet.
  final String? offeredVersion;

  /// Null while the app is not in a store.
  final String? storeUrl;

  /// Text of the operator.
  final String? message;
}

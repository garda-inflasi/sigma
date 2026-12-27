import 'package:app_links/app_links.dart';

/// Links that the phone gives to this app because its site says they belong together.
class DeepLinkService {
  const DeepLinkService();

  /// Starts with the link that opened the app.
  Stream<Uri> watch() => AppLinks().uriLinkStream;
}

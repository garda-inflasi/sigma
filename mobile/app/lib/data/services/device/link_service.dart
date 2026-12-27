import 'package:url_launcher/url_launcher.dart';

/// Opens an address outside the app.
class LinkService {
  const LinkService();

  Future<void> open(String url) => launchUrl(Uri.parse(url), mode: LaunchMode.externalApplication);
}

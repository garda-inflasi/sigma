/// One place where this account is signed in.
class DeviceSession {
  const DeviceSession({
    required this.id,
    required this.deviceName,
    this.appName,
    this.appVersion,
    this.operatingSystem,
    this.city,
    this.isWeb = false,
    this.isThisDevice = false,
    this.isNewLocation = false,
    required this.lastActiveAt,
  });

  final String id;
  final String deviceName;
  final String? appName;
  final String? appVersion;
  final String? operatingSystem;

  /// Estimated from the IP address.
  final String? city;
  final bool isWeb;
  final bool isThisDevice;
  final bool isNewLocation;
  final DateTime lastActiveAt;
}

enum SignInEventKind { signedIn, failed, signedOut, refreshed }

enum SignInMethod { password, google }

class SignInEvent {
  const SignInEvent({required this.kind, this.method, this.deviceName, this.city, required this.happenedAt});

  final SignInEventKind kind;
  final SignInMethod? method;
  final String? deviceName;
  final String? city;
  final DateTime happenedAt;
}

class Activity {
  const Activity(this.summary, this.happenedAt);

  /// Sentence of the server, shown as it is.
  final String summary;
  final DateTime happenedAt;
}

/// Part of a list that is loaded while scrolling.
class ListPage<T> {
  const ListPage(this.items, {this.nextCursor});

  final List<T> items;

  /// Null on the last page.
  final String? nextCursor;
}

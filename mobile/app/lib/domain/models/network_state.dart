/// Whether `api-mobile` answers, and over which network.
enum NetworkState {
  offline,
  wifi,
  cellular;

  bool get isOnline => this != offline;
}

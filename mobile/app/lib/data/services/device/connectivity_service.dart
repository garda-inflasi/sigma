import 'package:connectivity_plus/connectivity_plus.dart';

import '../../../domain/models/network_state.dart';

/// Which network the phone is on. Says nothing about whether the internet or the server can be reached.
class ConnectivityService {
  const ConnectivityService();

  Future<NetworkState> current() async => _convert(await Connectivity().checkConnectivity());

  Stream<NetworkState> watch() => Connectivity().onConnectivityChanged.map(_convert).distinct();

  static NetworkState _convert(List<ConnectivityResult> results) {
    if (results.any((result) => result == ConnectivityResult.wifi || result == ConnectivityResult.ethernet)) {
      return NetworkState.wifi;
    }
    return results.every((result) => result == ConnectivityResult.none)
        ? NetworkState.offline
        : NetworkState.cellular;
  }
}

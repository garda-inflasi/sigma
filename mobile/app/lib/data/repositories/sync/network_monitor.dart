import 'dart:async';

import '../../../domain/models/network_state.dart';
import '../../services/device/connectivity_service.dart';
import '../../services/sdk/generated/api/sdk.dart';

/// Online means that `api-mobile` answers: Wi-Fi without internet still counts as offline.
class NetworkMonitor {
  NetworkMonitor(this._openSdk, this._connectivity);

  /// While there is a network but no answer.
  static const _probeInterval = Duration(seconds: 30);

  final Future<Sdk> Function() _openSdk;
  final ConnectivityService _connectivity;

  /// The state now and after every change. Listens to the system only while somebody listens to it.
  Stream<NetworkState> watch() {
    StreamSubscription<NetworkState>? networks;
    StreamSubscription<AppEvent>? events;
    Timer? probe;
    NetworkState? shown;
    var network = NetworkState.offline;
    var isAnswering = true;
    late final StreamController<NetworkState> controller;

    Future<void> ask() async {
      // The answer itself does not matter: the SDK reports whether there was one.
      await (await _openSdk()).checkAppVersion();
    }

    void update() {
      if (controller.isClosed) return;
      final state = isAnswering ? network : NetworkState.offline;
      if (state != shown) controller.add(shown = state);
      final mustAsk = !isAnswering && network.isOnline;
      if (!mustAsk) {
        probe?.cancel();
        probe = null;
      } else {
        probe ??= Timer.periodic(_probeInterval, (_) => ask().ignore());
      }
    }

    void onNetwork(NetworkState current) {
      final isBack = !network.isOnline && current.isOnline;
      network = current;
      update();
      if (isBack) ask().ignore();
    }

    controller = StreamController(
      onListen: () async {
        networks = _connectivity.watch().listen(onNetwork);
        events = (await _openSdk()).watchEvents().listen((event) {
          if (event is! AppEvent_ConnectionChanged) return;
          isAnswering = event.field0;
          update();
        });
        onNetwork(await _connectivity.current());
      },
      onCancel: () async {
        probe?.cancel();
        await networks?.cancel();
        await events?.cancel();
        await controller.close();
      },
    );
    return controller.stream;
  }
}

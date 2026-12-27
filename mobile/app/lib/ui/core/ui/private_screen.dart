import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../view_models/device_privacy_viewmodel.dart';

/// Keeps [child] out of screenshots and the app switcher. For passwords, codes and keys.
class PrivateScreen extends ConsumerStatefulWidget {
  const PrivateScreen({super.key, required this.child});

  final Widget child;

  @override
  ConsumerState<PrivateScreen> createState() => _PrivateScreenState();
}

class _PrivateScreenState extends ConsumerState<PrivateScreen> {
  late final DevicePrivacyRepository _privacy;

  @override
  void initState() {
    super.initState();
    _privacy = ref.read(devicePrivacyRepositoryProvider)..protectScreen();
  }

  @override
  void dispose() {
    _privacy.releaseScreen();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

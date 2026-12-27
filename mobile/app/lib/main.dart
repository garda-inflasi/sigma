import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'ui/startup/widgets/startup_screen.dart';

void main() {
  runApp(const ProviderScope(child: GardaLapanganApp()));
}

class GardaLapanganApp extends StatelessWidget {
  const GardaLapanganApp({super.key});

  @override
  Widget build(BuildContext context) {
    return const MaterialApp(title: 'Garda Lapangan', home: StartupScreen());
  }
}

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'routing/router.dart';
import 'ui/auth/widgets/session_notices.dart';
import 'ui/core/themes/app_theme.dart';
import 'ui/core/ui/gl_toast.dart';

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  SystemChrome.setPreferredOrientations([DeviceOrientation.portraitUp]);
  LicenseRegistry.addLicense(_fontLicenses);
  runApp(const ProviderScope(child: GardaLapanganApp()));
}

Stream<LicenseEntry> _fontLicenses() async* {
  for (final font in const ['Inter', 'PlusJakartaSans', 'IBMPlexSans', 'JetBrainsMono']) {
    yield LicenseEntryWithLineBreaks([font], await rootBundle.loadString('assets/fonts/$font-OFL.txt'));
  }
}

class GardaLapanganApp extends ConsumerWidget {
  const GardaLapanganApp({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) => MaterialApp.router(
    title: 'Garda Lapangan',
    debugShowCheckedModeBanner: false,
    theme: AppTheme.light,
    // A dark theme comes in phase 2.
    themeMode: ThemeMode.light,
    locale: const Locale('id'),
    supportedLocales: const [Locale('id')],
    localizationsDelegates: GlobalMaterialLocalizations.delegates,
    routerConfig: ref.watch(routerProvider),
    builder: (_, child) => ToastHost(child: SessionNotices(child: child!)),
  );
}

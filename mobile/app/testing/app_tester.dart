import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:garda_lapangan/ui/core/themes/app_theme.dart';
import 'package:garda_lapangan/ui/core/ui/gl_toast.dart';

extension AppTester on WidgetTester {
  /// Phone of [size] in logical pixels, with the system bars taken off by [padding].
  void usePhone({Size size = const Size(390, 844), EdgeInsets padding = EdgeInsets.zero}) {
    view
      ..devicePixelRatio = 1
      ..physicalSize = size
      ..padding = FakeViewPadding(top: padding.top, bottom: padding.bottom)
      ..viewPadding = FakeViewPadding(top: padding.top, bottom: padding.bottom);
    addTearDown(view.reset);
  }

  /// [child] with the theme and toasts of the app. Motion is off unless asked for, so nothing repeats forever.
  Future<void> pumpThemed(Widget child, {double textScale = 1, bool hasMotion = false}) => pumpWidget(
    MaterialApp(
      debugShowCheckedModeBanner: false,
      theme: AppTheme.light,
      builder: (context, child) => MediaQuery(
        data: MediaQuery.of(
          context,
        ).copyWith(disableAnimations: !hasMotion, textScaler: TextScaler.linear(textScale)),
        child: ToastHost(child: child!),
      ),
      home: Scaffold(body: child),
    ),
  );
}

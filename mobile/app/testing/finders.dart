import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:garda_lapangan/ui/core/ui/gl_button.dart';

Finder button(String label) => find.widgetWithText(GlButton, label);

/// The large price on the card of Input.
Finder typedPrice(String price) => find.bySemanticsLabel('Harga Rp $price');

extension FieldTester on WidgetTester {
  Future<void> tapAndSettle(Finder finder) async {
    await tap(finder);
    await pumpAndSettle();
  }

  /// Scrolls to [finder] first.
  Future<void> reachAndTap(Finder finder) async {
    await ensureVisible(finder);
    await pumpAndSettle();
    await tapAndSettle(finder);
  }

  /// Types on the keypad of Input.
  Future<void> typePrice(String keys) async {
    for (final key in keys.split('')) {
      await tap(find.bySemanticsLabel(key));
      await pump();
    }
    await pumpAndSettle();
  }

  bool isEnabled(String label) => widget<GlButton>(button(label)).isEnabled;

  /// Lets toasts and other short timers end.
  Future<void> finish() => pumpAndSettle(const Duration(seconds: 6));

  /// Takes the app down, so nothing blinks or waits any more.
  Future<void> close() => pumpWidget(const SizedBox());
}

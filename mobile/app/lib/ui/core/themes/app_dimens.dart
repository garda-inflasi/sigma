import 'package:flutter/widgets.dart';

/// Spacing, radii, shadows and sizes. Same in every theme.
abstract final class AppDimens {
  static const space1 = 4.0;
  static const space2 = 8.0;
  static const space3 = 12.0;
  static const space4 = 16.0;
  static const space5 = 20.0;
  static const space6 = 24.0;

  /// Between cards on a screen.
  static const cardGap = 14.0;
  static const screenPadding = 16.0;
  static const signInPadding = 24.0;
  static const sheetPadding = 20.0;

  /// Content, nav, sheet and keypad stay readable on wide screens.
  static const maxContentWidth = 448.0;
  static const minTouchTarget = 48.0;

  static const navHeight = 68.0;
  static const navBottomGap = 22.0;
  static const navBottomGapCompact = 8.0;
  static const maxGestureBar = 34.0;
  static const compactBelowHeight = 748.0;

  static const radiusTag = BorderRadius.all(Radius.circular(8));
  static const radiusSmall = BorderRadius.all(Radius.circular(12));
  static const radiusThumbnail = BorderRadius.all(Radius.circular(13));
  static const radiusField = BorderRadius.all(Radius.circular(14));
  static const radiusMedium = BorderRadius.all(Radius.circular(16));
  static const radiusList = BorderRadius.all(Radius.circular(18));
  static const radiusHeader = BorderRadius.all(Radius.circular(20));
  static const radiusCard = BorderRadius.all(Radius.circular(22));
  static const radiusLarge = BorderRadius.all(Radius.circular(24));
  static const radiusKeypad = BorderRadius.all(Radius.circular(26));
  static const radiusSheet = BorderRadius.vertical(top: Radius.circular(28));
  static const radiusAvatar = BorderRadius.all(Radius.circular(28));
  static const radiusHero = BorderRadius.all(Radius.circular(40));
  static const radiusFull = BorderRadius.all(Radius.circular(999));

  /// Arcs inside the vectors of `brand.dart`.
  static const radiusLogo = Radius.circular(9);
  static const googleInner = Radius.circular(4.6);
  static const googleOuter = Radius.circular(10);
  static const googleHole = Radius.circular(6);

  static const cardShadow = [BoxShadow(color: Color(0x0A101828), offset: Offset(0, 1), blurRadius: 2)];
  static const heroShadow = [
    ...cardShadow,
    BoxShadow(color: Color(0x24101828), offset: Offset(0, 12), blurRadius: 28, spreadRadius: -18),
  ];
  static const floatingShadow = [
    BoxShadow(color: Color(0x29101828), offset: Offset(0, 12), blurRadius: 32, spreadRadius: -8),
    BoxShadow(color: Color(0x0F101828), offset: Offset(0, 2), blurRadius: 6, spreadRadius: -2),
  ];
}

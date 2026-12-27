import 'dart:math';
import 'dart:ui';

import 'package:flutter_test/flutter_test.dart';
import 'package:garda_lapangan/ui/core/themes/app_colors.dart';
import 'package:garda_lapangan/ui/core/themes/app_tones.dart';

double contrast(Color a, Color b) {
  final (lighter, darker) = (
    max(a.computeLuminance(), b.computeLuminance()),
    min(a.computeLuminance(), b.computeLuminance()),
  );
  return (lighter + 0.05) / (darker + 0.05);
}

void main() {
  const colors = AppColors.light;
  const tones = AppTones.light;

  test('every text and background pair of the design reaches 4.5:1', () {
    final pairs = <String, (Color, Color)>{
      'text on canvas': (colors.text, colors.canvas),
      'text on surface': (colors.text, colors.surface),
      'text on fill': (colors.text, colors.fill),
      'text on track': (colors.text, colors.track),
      'textMuted on surface': (colors.textMuted, colors.surface),
      'textMedium on canvas': (colors.textMedium, colors.canvas),
      'textMedium on segment': (colors.textMedium, colors.segment),
      'textMedium on fillStrong': (colors.textMedium, colors.fillStrong),
      'textMedium on fill': (colors.textMedium, colors.fill),
      'textMedium on disabled': (colors.textMedium, colors.disabled),
      'primary on segment': (colors.primary, colors.segment),
      'primary on badge': (colors.primary, colors.badge),
      'onPrimary on primary': (colors.onPrimary, colors.primary),
      'onPrimaryMuted on primary': (colors.onPrimaryMuted, colors.primary),
      'accentInk on surface': (colors.accentInk, colors.surface),
      'accentInk on fill': (colors.accentInk, colors.fill),
      'accentInk on canvas': (colors.accentInk, colors.canvas),
      'accentInk on map': (colors.accentInk, colors.map.ground),
      'dangerInk on surface': (colors.dangerInk, colors.surface),
      'dangerInk on canvas': (colors.dangerInk, colors.canvas),
      'surface on avatar': (colors.surface, colors.avatar),
      for (final (index, (soft, ink)) in colors.initials.indexed) 'initial $index': (ink, soft),
      for (final (name, tone) in [
        ('success', tones.success),
        ('warning', tones.warning),
        ('danger', tones.danger),
        ('accent', tones.accent),
        ('neutral', tones.neutral),
        ('info', tones.info),
        ('sharpDrop', tones.sharpDrop),
        ('drop', tones.drop),
        ('sharpRise', tones.sharpRise),
      ])
        name: (tone.ink, tone.soft),
      // Toasts and the median line.
      for (final (name, tone) in [
        ('success', tones.success),
        ('danger', tones.danger),
        ('accent', tones.accent),
      ])
        'surface on $name ink': (colors.surface, tone.ink),
    };
    final tooFaint = {
      for (final MapEntry(:key, value: (ink, background)) in pairs.entries)
        if (contrast(ink, background) < 4.5) key: contrast(ink, background).toStringAsFixed(2),
    };
    expect(tooFaint, isEmpty);
  });
}

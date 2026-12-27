import 'package:flutter_test/flutter_test.dart';
import 'package:garda_lapangan/ui/core/formatters.dart';

void main() {
  test('numbers are written the Indonesian way', () {
    expect(
      [formatRupiah(0), formatRupiah(950), formatRupiah(68000), formatRupiah(100000000)],
      ['Rp 0', 'Rp 950', 'Rp 68.000', 'Rp 100.000.000'],
    );
    expect([formatPercent(8.8), formatPercent(-3.04), formatPercent(-0.01)], ['+8,8%', '-3,0%', '0,0%']);
    expect([formatDistance(119.6), formatDistance(1240)], ['120 m', '1,2 km']);
    expect(formatMegabytes(420000), '0,42 MB');
  });

  test('times are in WIB, with the day only when it is another day', () {
    final now = DateTime.utc(2026, 12, 21, 2);
    expect(formatMoment(DateTime.utc(2026, 12, 21, 4), now), '11.00');
    // 17.30 UTC is already the next day in Aceh.
    expect(formatMoment(DateTime.utc(2026, 12, 21, 17, 30), now), 'Sel, 22 Des 00.30');
    expect(formatDateTime(DateTime.utc(2026, 12, 21, 1, 10)), '21 Des 2026, 08.10');
  });
}

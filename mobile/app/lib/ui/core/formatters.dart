/// Numbers and times as Indonesians write them. Everything an officer reads is in WIB, whatever the phone is set to.
library;

const _days = ['Sen', 'Sel', 'Rab', 'Kam', 'Jum', 'Sab', 'Min'];
const _months = ['Jan', 'Feb', 'Mar', 'Apr', 'Mei', 'Jun', 'Jul', 'Agu', 'Sep', 'Okt', 'Nov', 'Des'];

/// 68000 is "68.000".
String formatNumber(int value) {
  final digits = value.abs().toString();
  final grouped = StringBuffer(value < 0 ? '-' : '');
  for (var index = 0; index < digits.length; index++) {
    if (index > 0 && (digits.length - index) % 3 == 0) grouped.write('.');
    grouped.write(digits[index]);
  }
  return grouped.toString();
}

String formatRupiah(int value) => 'Rp ${formatNumber(value)}';

/// Always with its sign: "+8,8%".
String formatPercent(double percent) {
  final rounded = percent.toStringAsFixed(1);
  final isZero = double.parse(rounded) == 0;
  return '${percent < 0 || isZero ? '' : '+'}${isZero ? '0,0' : rounded.replaceAll('.', ',')}%';
}

/// "120 m" or "1,2 km".
String formatDistance(double meters) =>
    meters < 1000 ? '${meters.round()} m' : '${(meters / 1000).toStringAsFixed(1).replaceAll('.', ',')} km';

String formatMegabytes(int bytes, {int decimals = 2}) =>
    '${(bytes / 1000000).toStringAsFixed(decimals).replaceAll('.', ',')} MB';

/// The same moment on a clock in Aceh. Only for reading its fields.
DateTime toWib(DateTime time) {
  final utc = time.toUtc();
  return DateTime.utc(utc.year, utc.month, utc.day, utc.hour + 7, utc.minute, utc.second);
}

/// "09.12"
String formatTime(DateTime time) {
  final local = toWib(time);
  String two(int value) => value.toString().padLeft(2, '0');
  return '${two(local.hour)}.${two(local.minute)}';
}

/// "Sel, 22 Des"
String formatDay(DateTime time) {
  final local = toWib(time);
  return '${_days[local.weekday - 1]}, ${local.day} ${_months[local.month - 1]}';
}

/// "21 Des 2026, 08.10"
String formatDateTime(DateTime time) {
  final local = toWib(time);
  return '${local.day} ${_months[local.month - 1]} ${local.year}, ${formatTime(time)}';
}

bool isSameDay(DateTime first, DateTime second) {
  final (a, b) = (toWib(first), toWib(second));
  return a.year == b.year && a.month == b.month && a.day == b.day;
}

/// The time alone today, with the day otherwise.
String formatMoment(DateTime time, DateTime now) =>
    isSameDay(time, now) ? formatTime(time) : '${formatDay(time)} ${formatTime(time)}';

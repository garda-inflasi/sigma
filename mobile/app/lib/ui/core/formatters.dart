/// Numbers and times as Indonesians write them. Everything an officer reads is in WIB, whatever the phone is set to.
library;

const _days = ['Sen', 'Sel', 'Rab', 'Kam', 'Jum', 'Sab', 'Min'];
const _monthNames = [
  'Januari', 'Februari', 'Maret', 'April', 'Mei', 'Juni', //
  'Juli', 'Agustus', 'September', 'Oktober', 'November', 'Desember',
];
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

/// The server writes regions in capitals: "KOTA BANDA ACEH" is "Kota Banda Aceh". Other spellings stay.
String formatRegion(String name) => name != name.toUpperCase()
    ? name
    : name.toLowerCase().replaceAllMapped(
        RegExp(r'(^|[\s\-/(])(\S)'),
        (match) => '${match[1]}${match[2]!.toUpperCase()}',
      );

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

/// Heading of a day: "Hari ini", "Kemarin", or "Sen, 21 Des".
String formatDayHeading(DateTime time, DateTime now) {
  if (isSameDay(time, now)) return 'Hari ini';
  final (day, today) = (toWib(time), toWib(now));
  final isYesterday =
      DateTime.utc(day.year, day.month, day.day + 1) == DateTime.utc(today.year, today.month, today.day);
  return isYesterday ? 'Kemarin' : formatDay(time);
}

/// `2026-12` is "Desember 2026".
String formatMonth(String month) {
  final parts = month.split('-');
  final number = parts.length == 2 ? int.tryParse(parts[1]) ?? 0 : 0;
  return number < 1 || number > 12 ? month : '${_monthNames[number - 1]} ${parts[0]}';
}

/// "2 jam lalu"
String formatAgo(DateTime time, DateTime now) {
  final passed = now.difference(time);
  if (passed.inMinutes < 1) return 'baru saja';
  if (passed.inHours < 1) return '${passed.inMinutes} menit lalu';
  if (passed.inDays < 1) return '${passed.inHours} jam lalu';
  return passed.inDays < 30 ? '${passed.inDays} hari lalu' : formatDay(time);
}

/// Digits after +62, as people read them: "812 6677 4410".
String formatLocalPhone(String digits) => [
  for (var start = 0; start < digits.length; start = start == 0 ? 3 : start + 4)
    digits.substring(start, (start == 0 ? 3 : start + 4).clamp(0, digits.length)),
].join(' ');

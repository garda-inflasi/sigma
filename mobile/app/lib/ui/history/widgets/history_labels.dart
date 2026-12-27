import 'package:clock/clock.dart';
import 'package:flutter/widgets.dart';

import '../../../domain/models/history.dart';
import '../../../domain/models/price_entry.dart';
import '../../core/formatters.dart';
import '../../core/themes/app_tones.dart';
import '../../core/ui/timeline_step.dart';

/// Words and colours of an entry, the same in its row and in its sheet.
extension HistoryLabels on HistoryEntry {
  (String, Tone) pill(BuildContext context) {
    final tones = context.tones;
    return switch (state) {
      EntryState.pending => ('Di perangkat', tones.neutral),
      EntryState.sending => ('Mengirim', tones.accent),
      EntryState.rejected => ('Ditolak', tones.danger),
      EntryState.conflict => ('Perlu dicek', tones.danger),
      EntryState.photoPending || EntryState.done => switch (serverStatus) {
        ServerStatus.submitted || null => ('Menunggu validasi', tones.warning),
        ServerStatus.validated => ('Divalidasi', tones.accent),
        ServerStatus.published => ('Dipublikasi', tones.success),
        ServerStatus.rejected => ('Ditolak', tones.danger),
        ServerStatus.conflict || ServerStatus.draft => ('Perlu dicek', tones.danger),
      },
    };
  }

  /// "Peunayong" for Pasar Peunayong: every row is a market.
  String get shortMarketName => marketName.replaceFirst(RegExp('^Pasar '), '');

  /// The price arrived, the photo did not.
  bool get canSendPhoto =>
      localId != null &&
      serverStatus != null &&
      (photoState == PhotoState.local ||
          photoState == PhotoState.waitingForWifi ||
          photoState == PhotoState.failed);
}

typedef TimelineItem = ({String title, String description, TimelineState state});

/// "Perjalanan data": four steps, and one more for every time the price was changed.
List<TimelineItem> timelineOf(EntryDetail detail, {required bool isOnline, int? photoBytes}) {
  final entry = detail.entry;
  final now = clock.now();
  final recorded = formatMoment(entry.recordedAt, now);
  final isOnServer = entry.serverStatus != null;
  final receivedAt = detail.receivedAt;
  final decidedAt = detail.decidedAt;
  final byValidator =
      'Oleh validator kabupaten${decidedAt == null ? '' : ' · ${formatMoment(decidedAt, now)}'}';
  return [
    entry.localId == null
        ? (title: 'Dicatat', description: recorded, state: TimelineState.done)
        : (title: 'Disimpan di HP', description: '$recorded · ID lokal dibuat', state: TimelineState.done),
    switch (entry.state) {
      EntryState.rejected => (
        title: 'Tidak diterima server',
        description: entry.rejectionReason ?? 'Server menolak harga ini',
        state: TimelineState.failed,
      ),
      _ when isOnServer => (
        title: 'Terkirim ke server',
        description: receivedAt == null ? 'Diterima server' : 'Diterima ${formatMoment(receivedAt, now)}',
        state: TimelineState.done,
      ),
      EntryState.sending => (
        title: 'Terkirim ke server',
        description: 'Sedang dikirim',
        state: TimelineState.current,
      ),
      _ => (
        title: 'Terkirim ke server',
        description: isOnline ? 'Ikut antrean sinkron' : 'Menunggu sinyal',
        state: TimelineState.current,
      ),
    },
    for (final change in detail.priceChanges)
      (
        title: 'Harga diubah menjadi ${formatRupiah(change.price)}',
        description: formatMoment(change.changedAt, now),
        state: TimelineState.done,
      ),
    switch (entry.photoState) {
      PhotoState.uploaded => (
        title: 'Foto terunggah',
        description: photoBytes == null ? 'JPEG' : 'JPEG · ${formatMegabytes(photoBytes)}',
        state: TimelineState.done,
      ),
      PhotoState.none => (title: 'Foto terunggah', description: 'Tanpa foto', state: TimelineState.done),
      PhotoState.failed => (
        title: 'Foto belum terunggah',
        description: 'Gagal karena sinyal, bisa diulang',
        state: TimelineState.failed,
      ),
      PhotoState.local || PhotoState.waitingForWifi => (
        title: 'Foto belum terunggah',
        description: entry.photoState == PhotoState.local ? 'Ikut antrean sinkron' : 'Menunggu Wi-Fi',
        state: TimelineState.current,
      ),
    },
    switch (entry.serverStatus) {
      ServerStatus.submitted ||
      null => (title: 'Validasi', description: 'Menunggu giliran validasi', state: TimelineState.upcoming),
      ServerStatus.validated => (title: 'Divalidasi', description: byValidator, state: TimelineState.done),
      ServerStatus.published => (
        title: 'Divalidasi & dipublikasi',
        description: byValidator,
        state: TimelineState.done,
      ),
      ServerStatus.rejected => (
        title: 'Ditolak validator',
        description: byValidator,
        state: TimelineState.failed,
      ),
      ServerStatus.conflict => (
        title: 'Perlu dicek (409)',
        description: 'Berbeda dengan kiriman petugas lain',
        state: TimelineState.failed,
      ),
      ServerStatus.draft => (
        title: 'Perlu dicek',
        description: 'Dikembalikan validator untuk diperbaiki',
        state: TimelineState.failed,
      ),
    },
  ];
}

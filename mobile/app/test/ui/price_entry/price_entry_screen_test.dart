import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:garda_lapangan/domain/models/app_failure.dart';
import 'package:garda_lapangan/domain/models/evidence_photo.dart';
import 'package:garda_lapangan/domain/models/location.dart';
import 'package:garda_lapangan/domain/models/network_state.dart';
import 'package:garda_lapangan/domain/models/price_entry.dart';
import 'package:garda_lapangan/domain/models/sync_overview.dart';
import 'package:garda_lapangan/routing/routes.dart';
import 'package:garda_lapangan/ui/core/ui/price_keypad.dart';

import '../../../testing/fakes/app_fakes.dart';
import '../../../testing/finders.dart';
import '../../../testing/models/sample_data.dart';

void main() {
  late AppFakes fakes;
  setUp(() => fakes = AppFakes());

  Future<void> open(
    WidgetTester tester, {
    Size size = const Size(390, 844),
    EdgeInsets padding = EdgeInsets.zero,
    PriceEntryRequest? request,
  }) => fakes.pumpApp(tester, location: Routes.priceEntry, size: size, padding: padding, extra: request);

  testWidgets('starts with the first unfilled commodity of the first task', (tester) async {
    await open(tester);
    expect(find.text('Cabai Merah Keriting'), findsOneWidget);
    expect(find.text('Pasar Peunayong · komoditas 1 dari 8'), findsOneWidget);
    expect(find.text('Ketik harga'), findsOneWidget);
    expect(find.text('Di area · ±9 m'), findsOneWidget);
  });

  testWidgets('separators, comparison and warning follow every key', (tester) async {
    await open(tester);
    await tester.typePrice('63000');
    expect(typedPrice('63.000'), findsOneWidget);
    expect(find.text('+0,8% · Stabil'), findsOneWidget);
    await tester.tapAndSettle(find.bySemanticsLabel('Hapus angka'));
    expect(typedPrice('6.300'), findsOneWidget);
    await tester.longPress(find.bySemanticsLabel('Hapus angka'));
    await tester.pumpAndSettle();
    await tester.typePrice('68000');
    expect(find.text('+8,8% · Naik tajam'), findsOneWidget);
    expect(find.text('Jauh dari median, periksa lagi sebelum kirim.'), findsOneWidget);
    await tester.typePrice('123456');
    expect(typedPrice('680.001.234'), findsOneWidget, reason: 'nine digits at most');
  });

  testWidgets('A3, A4: no median means no comparison, and a regency median says so', (tester) async {
    fakes.referenceData.isRegencyMedian = true;
    await open(tester);
    expect(find.textContaining('Median 7 hari kabupaten', findRichText: true), findsOneWidget);
    await tester.tapAndSettle(find.text('Ganti'));
    await tester.tapAndSettle(find.text('Minyak Goreng Curah'));
    await tester.typePrice('17500');
    expect(find.text('Belum ada pembanding'), findsOneWidget);
    expect(find.textContaining('%'), findsNothing);
  });

  testWidgets('H7: nothing and too much are refused with the reason', (tester) async {
    await open(tester);
    await tester.tap(button('Kirim harga'));
    await tester.pump();
    expect(find.text('Masukkan harga dulu'), findsOneWidget);
    await tester.finish();
    await tester.typePrice('100000001');
    await tester.tap(button('Kirim harga'));
    await tester.pump();
    expect(find.text('Harga paling tinggi Rp 100.000.000'), findsOneWidget);
    expect(fakes.prices.saved, isEmpty);
    await tester.finish();
  });

  testWidgets('H4: two quick taps make one entry', (tester) async {
    fakes.prices.isWriting = Completer();
    await open(tester);
    await tester.typePrice('63000');
    final save = tester.getCenter(button('Kirim harga'));
    await tester.tapAt(save);
    await tester.tapAt(save);
    await tester.pump();
    await tester.tapAt(save);
    fakes.prices.isWriting!.complete();
    await tester.pumpAndSettle();
    expect(fakes.prices.saved, hasLength(1));
    await tester.finish();
  });

  testWidgets('H3: a full phone keeps the price, photo and commodity on the screen', (tester) async {
    fakes.prices.failure = const AppFailure('Penyimpanan ponsel penuh. Kosongkan sedikit ruang.');
    await open(tester);
    await tester.typePrice('63000');
    await tester.tap(button('Kirim harga'));
    await tester.pump();
    await tester.pump();
    expect(find.text('Penyimpanan ponsel penuh. Kosongkan sedikit ruang.'), findsOneWidget);
    expect(typedPrice('63.000'), findsOneWidget);
    expect(find.text('Cabai Merah Keriting'), findsOneWidget);
    await tester.finish();
  });

  group('the label and the toast say where the price is', () {
    Future<void> saveAndExpect(WidgetTester tester, String label, String toast) async {
      await open(tester);
      await tester.typePrice('63000');
      await tester.tap(button(label));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 100));
      expect(find.text(toast), findsOneWidget);
      await tester.finish();
    }

    testWidgets('accepted within three seconds', (tester) async {
      fakes.sync.delivery = DeliveryState.accepted;
      await saveAndExpect(tester, 'Kirim harga', 'Harga terkirim · menunggu validasi');
    });

    testWidgets('no answer yet', (tester) async {
      await saveAndExpect(tester, 'Kirim harga', 'Tersimpan di HP · dikirim otomatis saat online');
    });

    testWidgets('offline', (tester) async {
      fakes.sync.network = NetworkState.offline;
      await saveAndExpect(tester, 'Simpan ke perangkat', 'Tersimpan di HP · dikirim otomatis saat online');
    });

    testWidgets('automatic sync switched off', (tester) async {
      fakes.sync.hold([], isAutomatic: false);
      await saveAndExpect(tester, 'Simpan ke perangkat', 'Tersimpan di HP · kirim lewat Sinkronisasi');
    });

    testWidgets('a clock that runs ahead is what the officer has to fix', (tester) async {
      fakes.prices.isClockAhead = true;
      await saveAndExpect(
        tester,
        'Kirim harga',
        'Jam HP lebih cepat dari waktu sebenarnya. Perbaiki jam HP.',
      );
    });
  });

  testWidgets('collapsing the keypad keeps everything', (tester) async {
    await open(tester);
    await tester.typePrice('63000');
    await tester.tapAndSettle(find.bySemanticsLabel('Ciutkan keypad'));
    expect(find.byType(PriceKeypad), findsNothing);
    expect(typedPrice('63.000'), findsOneWidget);
    await tester.tapAndSettle(find.byType(KeypadPill));
    expect(find.byType(PriceKeypad), findsOneWidget);
    expect(typedPrice('63.000'), findsOneWidget);
  });

  group('location', () {
    testWidgets('KD12: refused means a price without coordinates, not a made-up point', (tester) async {
      fakes.prices
        ..location = null
        ..problem = LocationProblem.denied;
      await open(tester);
      expect(find.text('Izin belum diberikan'), findsOneWidget);
      expect(fakes.prices.locationRequests, everyElement(isFalse), reason: 'the reason comes first');
      await tester.tapAndSettle(find.text('Lokasi'));
      expect(find.textContaining('Hanya diambil saat Anda mencatat.'), findsOneWidget);
      await tester.tapAndSettle(button('Izinkan lokasi'));
      expect(fakes.prices.locationRequests.last, isTrue);
      await tester.tapAt(const Offset(195, 20));
      await tester.pumpAndSettle();
      await tester.typePrice('63000');
      await tester.tapAndSettle(button('Kirim harga'));
      expect(fakes.prices.saved.single.location, isNull);
      await tester.finish();
    });

    testWidgets('denied for good leads to the settings', (tester) async {
      fakes.prices
        ..location = null
        ..problem = LocationProblem.deniedForever;
      await open(tester);
      await tester.tapAndSettle(find.text('Lokasi'));
      await tester.tapAndSettle(button('Buka pengaturan'));
      expect(fakes.prices.openedSettings, 1);
    });

    testWidgets('outside the market is a warning with the distance, not a ban', (tester) async {
      fakes.prices.location = RecordedLocation(
        latitude: 5.5731,
        longitude: 95.3218,
        accuracyMeters: 12,
        source: LocationSource.gps,
        foundAt: DateTime.now(),
      );
      await open(tester);
      expect(find.text('Di luar · 1,1 km'), findsOneWidget);
      await tester.tapAndSettle(find.text('Lokasi'));
      expect(find.text('Di luar area · 1,1 km'), findsOneWidget);
      expect(find.textContaining('Harga tetap bisa disimpan.'), findsOneWidget);
      await tester.tapAndSettle(button('Gunakan lokasi ini'));
      await tester.typePrice('63000');
      await tester.tapAndSettle(button('Kirim harga'));
      expect(fakes.prices.saved, hasLength(1));
      await tester.finish();
    });

    testWidgets('H6: a mocked position is recorded as one', (tester) async {
      fakes.prices.location = SampleData.location(source: LocationSource.simulated);
      await open(tester);
      await tester.tapAndSettle(find.text('Lokasi'));
      expect(find.text('Simulasi'), findsOneWidget);
      await tester.tapAndSettle(button('Gunakan lokasi ini'));
      await tester.typePrice('63000');
      await tester.tapAndSettle(button('Kirim harga'));
      expect(fakes.prices.saved.single.location!.source, LocationSource.simulated);
      await tester.finish();
    });

    testWidgets('KD11: the map outside opens only when asked', (tester) async {
      await open(tester);
      await tester.tapAndSettle(find.text('Lokasi'));
      expect(fakes.prices.openedMaps, isEmpty);
      await tester.tapAndSettle(find.text('Buka di peta ↗'));
      expect(fakes.prices.openedMaps, hasLength(1));
    });
  });

  group('photo', () {
    testWidgets('goes with its commodity and never with another', (tester) async {
      await open(tester);
      await tester.tapAndSettle(find.text('Foto bukti'));
      await tester.tapAndSettle(find.text('Unggah galeri'));
      expect(fakes.prices.origins, [PhotoOrigin.gallery]);
      expect(find.text('Foto siap · dikompres 0,06 MB'), findsOneWidget);
      await tester.finish();
      await tester.tapAndSettle(button('Pakai foto ini'));
      expect(find.text('JPEG · 0,06 MB'), findsOneWidget);
      await tester.tapAndSettle(find.text('Ganti'));
      await tester.tapAndSettle(find.text('Bawang Putih'));
      expect(find.text('Belum ada · ketuk'), findsOneWidget);
      expect(fakes.prices.deletedPhotos, [fakes.prices.photo.path]);
      await tester.typePrice('38000');
      await tester.tapAndSettle(button('Kirim harga'));
      expect(fakes.prices.saved.single.photoPath, isNull);
      await tester.finish();
    });

    testWidgets('is saved with the price and can be removed', (tester) async {
      await open(tester);
      await tester.tapAndSettle(find.text('Foto bukti'));
      await tester.tapAndSettle(find.text('Ambil foto'));
      await tester.tapAndSettle(button('Hapus foto'));
      expect(find.text('Foto dihapus'), findsOneWidget);
      await tester.finish();
      await tester.tapAndSettle(find.text('Ambil foto'));
      await tester.finish();
      await tester.tapAndSettle(button('Pakai foto ini'));
      await tester.typePrice('63000');
      await tester.tapAndSettle(button('Kirim harga'));
      expect(fakes.prices.saved.single.photoPath, fakes.prices.photo.path);
      await tester.finish();
    });

    testWidgets('a refused camera offers the settings; the gallery still works', (tester) async {
      fakes.prices.photoProblem = PhotoProblem.cameraDenied;
      await open(tester);
      await tester.tapAndSettle(find.text('Foto bukti'));
      await tester.tapAndSettle(find.text('Ambil foto'));
      expect(find.text('Izin kamera dimatikan. Buka pengaturan HP untuk menyalakannya.'), findsOneWidget);
      fakes.prices.photoProblem = null;
      await tester.tapAndSettle(find.text('Unggah galeri'));
      expect(button('Pakai foto ini'), findsOneWidget);
      await tester.finish();
    });
  });

  testWidgets('a price that was recorded can be replaced, and the entry is named', (tester) async {
    fakes.sync.hold([SampleData.entry('DAG-RAS', 36000)]);
    await open(tester);
    await tester.tapAndSettle(find.text('Ganti'));
    await tester.tapAndSettle(find.text('Daging Ayam Ras'));
    expect(find.textContaining('Sudah tercatat Rp 36.000'), findsOneWidget);
  });

  testWidgets('without a task the markets of the regency are offered', (tester) async {
    fakes.tasks.tasks = [];
    await open(tester);
    await tester.tapAndSettle(find.text('Ganti'));
    expect(find.text('Peunayong'), findsOneWidget);
    expect(find.text('Seutui'), findsOneWidget);
    expect(find.text('Lambaro'), findsNothing);
    await tester.tapAndSettle(find.text('Beras Medium'));
    await tester.typePrice('13500');
    await tester.tapAndSettle(button('Kirim harga'));
    expect(fakes.prices.saved.single.taskId, isNull);
    expect(find.text('Input harga'), findsOneWidget, reason: 'there is no task to return to');
    await tester.finish();
  });

  /// The lowest thing above the keypad, and the keypad itself.
  (double, double) edges(WidgetTester tester) =>
      (tester.getRect(find.text('Foto bukti')).bottom, tester.getRect(find.byType(PriceKeypad)).top);

  testWidgets('H8: nothing scrolls or hides on 360×740 with three buttons', (tester) async {
    await open(tester, size: const Size(360, 740), padding: const EdgeInsets.only(top: 24, bottom: 48));
    await tester.typePrice('68000');
    expect(find.byType(PriceKeypad), findsOneWidget);
    final (content, keypad) = edges(tester);
    expect(content, lessThan(keypad));
    expect(find.text('Jauh dari median, periksa lagi sebelum kirim.').hitTestable(), findsOneWidget);
    final detail = tester.getRect(find.text('Belum ada · ketuk'));
    expect(detail.bottom, lessThanOrEqualTo(keypad));
  });

  testWidgets('H9: with text at 130% the keypad starts collapsed where it would cover', (tester) async {
    tester.platformDispatcher.textScaleFactorTestValue = 1.3;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await open(tester, size: const Size(360, 740), padding: const EdgeInsets.only(top: 24, bottom: 48));
    expect(tester.takeException(), isNull);
    if (find.byType(PriceKeypad).evaluate().isEmpty) {
      expect(find.byType(KeypadPill), findsOneWidget);
    } else {
      final (_, keypad) = edges(tester);
      expect(tester.getRect(find.text('Belum ada · ketuk')).bottom, lessThanOrEqualTo(keypad));
    }
    expect(find.text('Foto bukti').hitTestable(), findsOneWidget);
  });
}

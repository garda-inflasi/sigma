import 'package:clock/clock.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:garda_lapangan/domain/models/network_state.dart';
import 'package:garda_lapangan/domain/models/price_entry.dart';
import 'package:garda_lapangan/domain/models/sync_overview.dart';
import 'package:garda_lapangan/routing/routes.dart';
import 'package:garda_lapangan/ui/auth/widgets/sign_in_screen.dart';

import '../../../testing/fakes/app_fakes.dart';
import '../../../testing/fakes/fake_sync_repository.dart';
import '../../../testing/finders.dart';
import '../../../testing/models/sample_data.dart';

void main() {
  late AppFakes fakes;
  late FakeSyncRepository sync;

  setUp(() {
    fakes = AppFakes();
    // Rounds at the start of the app leave the queue alone.
    sync = fakes.sync..isServerReachable = false;
  });

  void testAtNine(String description, Future<void> Function(WidgetTester tester) body) =>
      testWidgets(description, (tester) => withClock(Clock.fixed(SampleData.now), () => body(tester)));

  Future<void> open(WidgetTester tester) => fakes.pumpApp(tester, location: Routes.sync);

  testAtNine('the hero has a word for every state', (tester) async {
    await open(tester);
    Future<void> show(SyncOverview overview, NetworkState network, String title, String detail) async {
      sync
        ..queue = overview
        ..network = network;
      await tester.pumpAndSettle();
      expect(find.text(title), findsOneWidget);
      expect(find.text(detail), findsOneWidget);
    }

    final queue = SampleData.queue();
    final time = SampleData.today(8, 42);
    await show(
      FakeSyncRepository.overview(queue, isRunning: true, sent: 1),
      NetworkState.wifi,
      'Mengirim 2 dari 3',
      'Aman bila sinyal putus lagi',
    );
    expect(button('Sedang menyinkronkan…'), findsOneWidget);
    await show(
      FakeSyncRepository.overview(queue, lastSyncedAt: time),
      NetworkState.wifi,
      '3 entri belum terkirim',
      'Terakhir sinkron 08.42',
    );
    await show(
      FakeSyncRepository.overview(queue),
      NetworkState.offline,
      '3 entri tersimpan di HP',
      'Menunggu sinyal untuk dikirim',
    );
    await show(
      const SyncOverview(),
      NetworkState.offline,
      'Tidak ada antrean',
      'Menunggu sinyal untuk dikirim',
    );
    await show(
      SyncOverview(lastSyncedAt: time),
      NetworkState.wifi,
      'Semua data terkirim',
      'Terakhir sinkron 08.42',
    );
    expect(find.text('Antrean kosong'), findsOneWidget);
    await tester.finish();
  });

  testAtNine('S7: photos that wait for Wi-Fi are visible and do not alarm', (tester) async {
    sync
      ..network = NetworkState.cellular
      ..queue = FakeSyncRepository.overview(
        [
          SampleData.entry(
            'TLR-RAS',
            29000,
            state: EntryState.photoPending,
            photoState: PhotoState.waitingForWifi,
          ),
        ],
        doPhotosNeedWifi: true,
        lastSyncedAt: SampleData.today(9, 31),
      );
    await open(tester);
    expect(find.text('Semua data terkirim'), findsOneWidget);
    expect(find.text('Foto menunggu Wi-Fi · terakhir 09.31'), findsOneWidget);
    expect(find.text('Tunggu Wi-Fi'), findsOneWidget);
  });

  testAtNine('every entry shows its state, and why it was refused', (tester) async {
    sync.hold([
      ...SampleData.queue(),
      SampleData.entry(
        'GLS-PSR',
        18000,
        state: EntryState.rejected,
        problem: 'Komoditas ini sudah tidak dipantau.',
      ),
    ]);
    await open(tester);
    await tester.drag(find.text('Antrean di perangkat'), const Offset(0, -500));
    await tester.pumpAndSettle();
    expect(find.text('Menunggu'), findsNWidgets(2));
    expect(find.text('Foto gagal'), findsOneWidget);
    expect(find.text('Rp 29.000 · a3f1…9c · 08.40 · foto'), findsOneWidget);
    expect(find.text('Komoditas ini sudah tidak dipantau.'), findsOneWidget);
    await tester.tapAndSettle(find.text('Ditolak'));
    expect(find.text('Input harga'), findsOneWidget);
    expect(find.text('Gula Pasir'), findsOneWidget);
  });

  testAtNine('the button tells what came of it', (tester) async {
    sync.network = NetworkState.offline;
    await open(tester);
    final before = sync.triggers.length;
    await tester.tap(button('Sinkron sekarang'));
    await tester.pump();
    expect(find.text('Belum ada sinyal. Data tetap aman di HP.'), findsOneWidget);
    expect(sync.triggers, hasLength(before));
    await tester.finish();
    sync.network = NetworkState.wifi;
    await tester.finish();
    await tester.tap(button('Sinkron sekarang'));
    await tester.pump();
    expect(find.text('Semua data sudah terkirim'), findsOneWidget);
    sync
      ..hold(SampleData.queue())
      ..isServerReachable = true;
    await tester.finish();
    await tester.tap(button('Sinkron sekarang'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    expect(sync.triggers.last, SyncTrigger.manual);
    expect(find.text('Semua data terkirim'), findsNWidgets(2), reason: 'hero and toast');
    await tester.finish();
  });

  testAtNine('the switches', (tester) async {
    await open(tester);
    await tester.tap(find.text('Sinkron otomatis di latar belakang'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    expect(sync.queue.isAutomatic, isFalse);
    expect(find.text('Sinkron otomatis mati · pakai tombol manual'), findsOneWidget);
    await tester.finish();
    await tester.tapAndSettle(find.text('Foto hanya lewat Wi-Fi'));
    expect(sync.queue.doPhotosNeedWifi, isTrue);
  });

  testAtNine('S4: a new code of conduct is asked for where the queue stands still', (tester) async {
    sync.hold(SampleData.queue(), isAcceptanceRequired: true);
    await open(tester);
    expect(find.text('Ada kode etik baru yang perlu disetujui dulu'), findsOneWidget);
    await tester.tapAndSettle(button('Baca dan setujui'));
    await tester.tapAndSettle(find.text('Saya telah membaca dan menyetujui kode etik ini'));
    final before = sync.triggers.length;
    await tester.tapAndSettle(button('Setuju'));
    expect(sync.triggers.length, greaterThan(before), reason: 'what waited goes at once');
    await tester.finish();
  });

  group('signal', () {
    testAtNine('coming back is announced, then sending starts 700 ms later', (tester) async {
      sync
        ..network = NetworkState.offline
        ..hold(SampleData.queue());
      await fakes.pumpApp(tester, location: Routes.tasks);
      sync.triggers.clear();
      sync.network = NetworkState.wifi;
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 600));
      expect(find.text('Sinyal kembali · sinkron otomatis berjalan'), findsOneWidget);
      expect(sync.triggers, isEmpty);
      await tester.pump(const Duration(milliseconds: 150));
      expect(sync.triggers, [SyncTrigger.signalRestored]);
      await tester.finish();
    });

    testAtNine('one that comes and goes is announced once', (tester) async {
      await fakes.pumpApp(tester, location: Routes.tasks);
      sync.triggers.clear();
      sync.network = NetworkState.offline;
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 100));
      expect(find.text('Mode offline · input tetap bisa dilakukan'), findsOneWidget);
      for (final network in [NetworkState.wifi, NetworkState.offline, NetworkState.wifi]) {
        sync.network = network;
        await tester.pump(const Duration(milliseconds: 300));
        expect(find.text('Kembali online'), findsNothing);
      }
      await tester.pump(const Duration(seconds: 3));
      await tester.pump(const Duration(milliseconds: 100));
      expect(find.text('Kembali online'), findsOneWidget);
      expect(sync.triggers, isEmpty, reason: 'there was nothing to send');
      await tester.finish();
    });
  });

  group('S10: signing out', () {
    Future<void> openSheet(WidgetTester tester) async {
      sync.hold(SampleData.queue());
      await fakes.pumpApp(tester, location: Routes.profile);
      await tester.reachAndTap(find.text('Keluar'));
      expect(find.textContaining('Masih ada 3 entri belum terkirim di HP ini.'), findsOneWidget);
    }

    testAtNine('sends first, and stays when something is left', (tester) async {
      await openSheet(tester);
      await tester.tapAndSettle(button('Sinkron dulu, lalu keluar'));
      expect(fakes.auth.calls, isEmpty);
      expect(find.textContaining('Masih ada 3 entri yang belum terkirim.'), findsOneWidget);
      sync.isServerReachable = true;
      await tester.tapAndSettle(button('Sinkron dulu, lalu keluar'));
      expect(fakes.auth.calls, ['signOut']);
      expect(find.byType(SignInScreen), findsOneWidget);
      expect(sync.stops, 1);
      await tester.finish();
    });

    testAtNine('or gives up the queue, which has to be said in so many words', (tester) async {
      await openSheet(tester);
      await tester.tapAndSettle(button('Keluar tanpa sinkron'));
      expect(fakes.auth.calls, ['signOut discard']);
      await tester.finish();
    });

    testAtNine('offline it says what a signal is needed for', (tester) async {
      sync.network = NetworkState.offline;
      await openSheet(tester);
      await tester.tap(button('Sinkron dulu, lalu keluar'));
      await tester.pump();
      expect(find.text('Butuh sinyal untuk sinkron.'), findsOneWidget);
      await tester.finish();
      await tester.tapAndSettle(find.text('Semua perangkat'));
      await tester.tap(button('Keluar tanpa sinkron'));
      await tester.pump();
      expect(find.text('Butuh sinyal untuk keluar dari semua perangkat.'), findsOneWidget);
      expect(fakes.auth.calls, isEmpty);
      await tester.finish();
    });
  });
}

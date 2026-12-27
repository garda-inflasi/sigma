import 'package:garda_lapangan/domain/models/code_of_conduct.dart';
import 'package:garda_lapangan/domain/models/location.dart';
import 'package:garda_lapangan/domain/models/price_entry.dart';
import 'package:garda_lapangan/domain/models/reference_data.dart';
import 'package:garda_lapangan/domain/models/task.dart';

/// The market, commodities and officer of the prototype, so a golden can be laid next to `docs/tasks-app/acuan/`.
abstract final class SampleData {
  static const officerName = 'Aulia Rahman';
  static const officerEmail = 'aulia@contoh.go.id';
  static const region = 'Kota Banda Aceh';
  static const profile = OfficerProfile(name: officerName, regencyCode: '11.71', regencyName: region);

  /// Monday 21 December 2026, 09.30 WIB.
  static final now = DateTime.utc(2026, 12, 21, 2, 30);

  static DateTime today(int hour, int minute) => DateTime.utc(2026, 12, 21, hour - 7, minute);

  static const markets = [
    Market(
      id: 'BNA-PNY',
      name: 'Pasar Peunayong',
      regencyCode: '1171',
      latitude: 5.5631,
      longitude: 95.3218,
      radiusMeters: 350,
    ),
    Market(
      id: 'ABR-LMB',
      name: 'Pasar Lambaro',
      regencyCode: '1106',
      latitude: 5.5091,
      longitude: 95.3712,
      radiusMeters: 500,
    ),
    Market(
      id: 'BNA-LMN',
      name: 'Pasar Al-Mahirah',
      regencyCode: '1171',
      latitude: 5.5652,
      longitude: 95.3069,
      radiusMeters: 300,
    ),
    Market(
      id: 'BNA-STU',
      name: 'Pasar Seutui',
      regencyCode: '1171',
      latitude: 5.5480,
      longitude: 95.3183,
      radiusMeters: 250,
    ),
  ];

  /// Checklist of Pasar Peunayong.
  static const commodities = [
    Commodity(id: 'CBM-KRT', name: 'Cabai Merah Keriting', unit: 'kg'),
    Commodity(id: 'BWP-HON', name: 'Bawang Putih', unit: 'kg'),
    Commodity(id: 'GLS-PSR', name: 'Gula Pasir', unit: 'kg'),
    Commodity(id: 'BRS-MED', name: 'Beras Medium', unit: 'kg'),
    Commodity(id: 'TLR-RAS', name: 'Telur Ayam Ras', unit: 'kg'),
    Commodity(id: 'DAG-RAS', name: 'Daging Ayam Ras', unit: 'kg'),
    Commodity(id: 'BWM-LKL', name: 'Bawang Merah', unit: 'kg'),
    Commodity(id: 'MYK-CRH', name: 'Minyak Goreng Curah', unit: 'liter'),
  ];

  static const medians = {
    'CBM-KRT': 62500,
    'BWP-HON': 38000,
    'GLS-PSR': 18000,
    'BRS-MED': 13200,
    'TLR-RAS': 28500,
    'DAG-RAS': 35500,
    'BWM-LKL': 39500,
  };

  static const referenceData = ReferenceData(markets: markets, commodities: commodities);

  static const codeOfConduct = CodeOfConduct(
    version: 'v1.0',
    title: 'Kode etik pencacah',
    points: [
      CodeOfConductPoint(
        'Harga dicatat sesuai transaksi di lapangan, tanpa dibulatkan.',
        title: 'Mencatat harga transaksi apa adanya',
      ),
      CodeOfConductPoint(
        'Pencatatan dilakukan di pasar, bukan dari ingatan.',
        title: 'Hadir di area pasar yang ditugaskan',
      ),
      CodeOfConductPoint(
        'Termasuk barang, potongan harga, atau janji.',
        title: 'Tidak menerima imbalan dari pihak mana pun',
      ),
      CodeOfConductPoint(
        'Nama dan foto pedagang tidak dibagikan.',
        title: 'Menjaga kerahasiaan data pedagang',
      ),
      CodeOfConductPoint('Lebih baik bertanya daripada menebak.', title: 'Melapor ke koordinator bila ragu'),
    ],
  );

  /// 32 m from the centre of Pasar Peunayong.
  static RecordedLocation location({LocationSource source = LocationSource.gps}) =>
      RecordedLocation(latitude: 5.5633, longitude: 95.3220, accuracyMeters: 9, source: source, foundAt: now);

  static PriceEntry entry(
    String commodityId,
    int price, {
    EntryState state = EntryState.pending,
    PhotoState photoState = PhotoState.none,
    DateTime? recordedAt,
    PriceConflict? conflict,
    String? problem,
    String? localId,
  }) {
    final commodity = commodities.firstWhere((commodity) => commodity.id == commodityId);
    return PriceEntry(
      localId: localId ?? 'a3f1-$commodityId-9c',
      marketId: 'BNA-PNY',
      marketName: 'Pasar Peunayong',
      commodityId: commodityId,
      commodityName: commodity.name,
      unit: commodity.unit,
      price: price,
      recordedAt: recordedAt ?? today(9, 5),
      location: location(),
      taskId: 'pny',
      state: state,
      photoState: photoState,
      conflict: conflict,
      problem: problem,
    );
  }

  /// The queue of the prototype.
  static List<PriceEntry> queue() => [
    entry(
      'TLR-RAS',
      29000,
      state: EntryState.photoPending,
      photoState: PhotoState.failed,
      recordedAt: today(8, 40),
    ),
    entry('DAG-RAS', 36000),
    entry('MYK-CRH', 17500, recordedAt: today(9, 20)),
  ];

  static PriceEntry conflict() => entry(
    'BWM-LKL',
    42000,
    state: EntryState.conflict,
    recordedAt: today(9, 12),
    conflict: PriceConflict(otherPrice: 38000, otherRecordedAt: today(8, 5), median: 39500),
  );

  static FieldTask task(
    String id,
    int market,
    int done,
    int target,
    TaskStatus status,
    int hour,
    int minute,
  ) => FieldTask(
    id: id,
    marketId: markets[market].id,
    marketName: markets[market].name,
    status: status,
    completedCount: done,
    target: target,
    dueAt: today(hour, minute),
  );

  static List<FieldTask> tasks() => [
    task('pny', 0, 5, 8, TaskStatus.inProgress, 11, 0),
    task('lmb', 1, 2, 6, TaskStatus.overdue, 9, 0),
    task('lmn', 2, 0, 4, TaskStatus.notStarted, 14, 0),
    task('stu', 3, 0, 5, TaskStatus.notStarted, 15, 30),
  ];

  static List<TaskItem> checklist() => [
    for (final commodity in commodities)
      switch (commodity.id) {
        'BRS-MED' => _item(commodity, TaskItemState.onServer, 13500, ServerStatus.validated),
        'TLR-RAS' => _item(commodity, TaskItemState.photoPending, 29000),
        'DAG-RAS' => _item(commodity, TaskItemState.onPhone, 36000),
        'BWM-LKL' => _item(commodity, TaskItemState.onServer, 42000, ServerStatus.conflict),
        'MYK-CRH' => _item(commodity, TaskItemState.onPhone, 17500),
        _ => TaskItem(commodityId: commodity.id, name: commodity.name, unit: commodity.unit),
      },
  ];

  static TaskItem _item(Commodity commodity, TaskItemState state, int price, [ServerStatus? status]) =>
      TaskItem(
        commodityId: commodity.id,
        name: commodity.name,
        unit: commodity.unit,
        state: state,
        price: price,
        serverStatus: status,
        localId: 'a3f1-${commodity.id}-9c',
      );
}

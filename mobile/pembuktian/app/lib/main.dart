// Pembuktian tahap 0. Layar ini alat ukur, bukan rancangan; dibuang di task 02.
import 'dart:io';
import 'dart:math';

import 'package:flutter/material.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:path_provider/path_provider.dart';
import 'package:workmanager/workmanager.dart';

import 'src/rust/api/sdk.dart';
import 'src/rust/frb_generated.dart';

const basis = String.fromEnvironment('BASIS', defaultValue: 'https://api-mobile.gardainflasi.id');
const tanpaSdk = bool.fromEnvironment('TANPA_SDK');
const namaTugas = 'id.sementara.garda.gardaBukti.sinkron';

const brankas = FlutterSecureStorage(
  iOptions: IOSOptions(accessibility: KeychainAccessibility.first_unlock_this_device),
);

Future<Sdk> bukaSdk() async {
  await RustLib.init(
    externalLibrary: Platform.isIOS ? ExternalLibrary.process(iKnowHowToUseIt: true) : null,
  );
  final folder = await getApplicationSupportDirectory();
  final idBerkas = File('${folder.path}/device_id');
  if (!idBerkas.existsSync()) idBerkas.writeAsStringSync(_uuid());
  return Sdk.buka(
    basis: basis,
    folder: folder.path,
    platform: Platform.isIOS ? 'ios' : 'android',
    deviceId: idBerkas.readAsStringSync(),
    baca: (kunci) => brankas.read(key: kunci),
    tulis: (kunci, nilai) async {
      await brankas.write(key: kunci, value: nilai);
      return true;
    },
  );
}

String _uuid() {
  final acak = Random.secure();
  final b = List<int>.generate(16, (_) => acak.nextInt(256));
  b[6] = (b[6] & 0x0f) | 0x40;
  b[8] = (b[8] & 0x3f) | 0x80;
  final h = b.map((x) => x.toRadixString(16).padLeft(2, '0')).join();
  return '${h.substring(0, 8)}-${h.substring(8, 12)}-${h.substring(12, 16)}-${h.substring(16, 20)}-${h.substring(20)}';
}

/// Tanpa token, sandi, atau email.
Future<void> catat(String sumber, String isi) async {
  final folder = await getApplicationSupportDirectory();
  final baris = '${DateTime.now().toIso8601String()} [$sumber] $isi';
  File('${folder.path}/hasil.log').writeAsStringSync('$baris\n', mode: FileMode.append, flush: true);
  // ignore: avoid_print
  print('BUKTI $baris');
}

Future<String> sinkron(Sdk sdk, {required bool paksaRefresh}) async {
  final awal = sdk.jejak();
  String hasil;
  try {
    hasil = 'terkirim=${await sdk.sinkronkan(paksaRefresh: paksaRefresh)}';
  } catch (e) {
    hasil = 'gagal=$e';
  }
  final akhir = sdk.jejak();
  return '$hasil pid=${akhir.pid} pidDart=$pid sdk=${akhir.alamat} '
      'refresh=${awal.jumlahRefresh}->${akhir.jumlahRefresh}';
}

@pragma('vm:entry-point')
void tugasLatar() {
  Workmanager().executeTask((nama, _) async {
    WidgetsFlutterBinding.ensureInitialized();
    try {
      await catat('latar', await sinkron(await bukaSdk(), paksaRefresh: true));
    } catch (e) {
      await catat('latar', 'gagal sebelum sinkron: $e');
    }
    return true;
  });
}

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  Sdk? sdk;
  if (!tanpaSdk) {
    sdk = await bukaSdk();
    await Workmanager().initialize(tugasLatar);
  }
  runApp(MaterialApp(home: Layar(sdk: sdk)));
  if (sdk != null) await otomatis(sdk);
}

/// Simulator iOS tidak bisa diketuk dari baris perintah: urutannya dijalankan sendiri bila ada `uji.txt` (email, sandi)
/// di folder aplikasi. Berkasnya dihapus sebelum dipakai.
Future<void> otomatis(Sdk sdk) async {
  final berkas = File('${(await getApplicationSupportDirectory()).path}/uji.txt');
  if (!berkas.existsSync()) return;
  final [email, sandi, ...] = berkas.readAsStringSync().trim().split(' ');
  berkas.deleteSync();
  for (final (nama, f) in <(String, Future<Object?> Function())>[
    ('Masuk', () async {
      await sdk.masuk(email: email, sandi: sandi);
      return 'ok';
    }),
    ('Cipher', sdk.versiCipher),
    ('Cek jaringan', sdk.cekJaringan),
    ('Refresh serentak', () => sdk.ujiSerentak(n: 20)),
    ('Sinkron', () => sinkron(sdk, paksaRefresh: true)),
    ('Jadwalkan latar', () async {
      await Workmanager().registerProcessingTask(namaTugas, namaTugas);
      return 'terjadwal';
    }),
  ]) {
    try {
      await catat('otomatis', '$nama: ${await f()}');
    } catch (e) {
      await catat('otomatis', '$nama gagal: $e');
    }
  }
}

class Layar extends StatefulWidget {
  const Layar({super.key, required this.sdk});
  final Sdk? sdk;
  @override
  State<Layar> createState() => _LayarState();
}

class _LayarState extends State<Layar> {
  final email = TextEditingController(), sandi = TextEditingController();
  String hasil = 'siap';

  Future<void> jalan(String nama, Future<Object?> Function(Sdk) f) async {
    final sdk = widget.sdk;
    if (sdk == null) return;
    String isi;
    try {
      isi = '$nama: ${await f(sdk)}';
    } catch (e) {
      isi = '$nama gagal: $e';
    }
    await catat('layar', isi);
    if (mounted) setState(() => hasil = isi);
  }

  @override
  Widget build(BuildContext context) {
    final aksi = <String, Future<Object?> Function(Sdk)>{
      'Masuk': (s) async {
        await s.masuk(email: email.text.trim(), sandi: sandi.text);
        sandi.clear();
        return 'ok';
      },
      'Cipher': (s) => s.versiCipher(),
      'Simpan harga': (s) => s.simpanHarga(pasarId: 'PSR-1171-01', komoditasId: 'CBM-KRT', harga: 63000),
      'Menunggu': (s) => s.jumlahMenunggu(),
      'Sinkron': (s) => sinkron(s, paksaRefresh: false),
      'Refresh serentak': (s) async => 'jumlah refresh=${await s.ujiSerentak(n: 20)}',
      'Cek jaringan': (s) => s.cekJaringan(),
      'Jadwalkan latar': (s) async {
        if (Platform.isIOS) {
          await Workmanager().registerProcessingTask(namaTugas, namaTugas);
          return 'terjadwal; pid=${s.jejak().pid} sdk=${s.jejak().alamat}';
        }
        await Workmanager().registerOneOffTask(
          namaTugas,
          namaTugas,
          initialDelay: const Duration(seconds: 15),
          constraints: Constraints(networkType: NetworkType.connected),
          existingWorkPolicy: ExistingWorkPolicy.replace,
        );
        final j = s.jejak();
        return 'terjadwal; pid=${j.pid} sdk=${j.alamat}';
      },
    };
    return Scaffold(
      body: SafeArea(
        child: ListView(
          padding: const EdgeInsets.all(16),
          children: [
            TextField(controller: email, decoration: const InputDecoration(labelText: 'Email')),
            TextField(controller: sandi, obscureText: true, decoration: const InputDecoration(labelText: 'Sandi')),
            for (final a in aksi.entries)
              FilledButton(onPressed: () => jalan(a.key, a.value), child: Text(a.key)),
            SelectableText(hasil),
          ],
        ),
      ),
    );
  }
}

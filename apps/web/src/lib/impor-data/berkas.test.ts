import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { SPESIFIKASI_IMPOR, kolomJenis } from "@/lib/api/impor-data";
import { XLSX_CONTOH_BASE64 } from "./__fixtures__/contoh-xlsx";
import {
  MAKS_BARIS_IMPOR,
  bacaBerkasImpor,
  bacaXlsx,
  deteksiPemisah,
  jenisBerkas,
  normalisasiHeader,
  rapikanAngkaXlsx,
  selXlsxKeTeks,
  susunBaris,
  templatCsv,
  uraiCsv,
} from "./berkas";

const INFLASI = SPESIFIKASI_IMPOR.inflasi;
const berkas = (isi: BlobPart, nama: string) => new File([isi], nama);

describe("normalisasiHeader", () => {
  it("trim, huruf kecil, spasi dan tanda hubung jadi garis bawah", () => {
    assert.equal(normalisasiHeader("  Wilayah Kode "), "wilayah_kode");
    assert.equal(normalisasiHeader("Inflasi-YoY"), "inflasi_yoy");
    assert.equal(
      normalisasiHeader("surplus - defisit  ton"),
      "surplus_defisit_ton",
    );
    assert.equal(normalisasiHeader("\uFEFFperiode"), "periode");
    assert.equal(normalisasiHeader("stok_ton"), "stok_ton");
    assert.equal(normalisasiHeader("   "), "");
  });
});

describe("uraiCsv", () => {
  it("mendeteksi pemisah koma dan titik koma dari baris header", () => {
    assert.equal(deteksiPemisah("a,b,c\n1;2;3"), ",");
    assert.equal(deteksiPemisah("a;b;c\n1,5;2;3"), ";");
    assert.equal(deteksiPemisah('"a;b",c\n'), ",");
    assert.equal(deteksiPemisah("tunggal"), ",");
  });

  it("CSV titik koma ekspor Excel Indonesia dengan desimal koma dan BOM", () => {
    const m = uraiCsv(
      "\uFEFFwilayah_kode;periode;ihk\r\n11;2026-11;108,52\r\n",
    );
    assert.deepEqual(m, [
      ["wilayah_kode", "periode", "ihk"],
      ["11", "2026-11", "108,52"],
    ]);
  });

  it("sel berkutip: pemisah, kutip ganda, dan baris baru di dalam sel", () => {
    const m = uraiCsv(
      'kode,instrumen,pagu\nOPM,"Operasi pasar, murah",100\nSUB,"Subsidi ""ongkos""\nangkut",200\n',
    );
    assert.deepEqual(m, [
      ["kode", "instrumen", "pagu"],
      ["OPM", "Operasi pasar, murah", "100"],
      ["SUB", 'Subsidi "ongkos"\nangkut', "200"],
    ]);
  });

  it("akhir baris CR saja dan baris terakhir tanpa baris baru", () => {
    assert.deepEqual(uraiCsv("a;b\r1;2\r3;4"), [
      ["a", "b"],
      ["1", "2"],
      ["3", "4"],
    ]);
  });

  it("arahan sep=; dari Excel dibuang dan dipakai sebagai pemisah", () => {
    assert.deepEqual(uraiCsv("sep=;\na;b,c\n1;2,5\n"), [
      ["a", "b,c"],
      ["1", "2,5"],
    ]);
  });

  it("pemisah bisa dipaksa", () => {
    assert.deepEqual(uraiCsv("a,b;c\n", ";"), [["a,b", "c"]]);
  });

  it("sel kosong dan pemisah di akhir tetap menjadi sel", () => {
    assert.deepEqual(uraiCsv("a,b,c\n1,,\n"), [
      ["a", "b", "c"],
      ["1", "", ""],
    ]);
  });

  it("kutip yang tidak ditutup adalah galat dengan nomor barisnya", () => {
    assert.throws(
      () => uraiCsv('a,b\n1,2\n3,"belum ditutup\n'),
      /baris 3 tidak ditutup/,
    );
  });
});

describe("susunBaris", () => {
  const matriks = (...baris: string[][]) => baris;

  it("header dinormalkan; hanya kolom yang dikenal dikirim, sisanya dilaporkan", () => {
    const h = susunBaris(
      matriks(
        [
          "Wilayah Kode",
          "Periode",
          "IHK",
          "Inflasi-MtM",
          "inflasi yoy",
          "inflasi_ytd",
          "Catatan",
        ],
        [" 11 ", "2026-11", "108,52", "0,31", "2,14", "1,97", "abaikan"],
      ),
      INFLASI,
    );
    assert.ok(h.ok);
    assert.deepEqual(h.baris, [
      {
        wilayah_kode: "11",
        periode: "2026-11",
        ihk: "108,52",
        inflasi_mtm: "0,31",
        inflasi_yoy: "2,14",
        inflasi_ytd: "1,97",
      },
    ]);
    assert.deepEqual(h.kolomDiabaikan, ["catatan"]);
  });

  it("kolom opsional yang tidak ada tidak dikirim; sel yang hilang menjadi teks kosong", () => {
    const h = susunBaris(
      matriks(
        ["kabupaten_kode", "komoditas_kode", "periode", "surplus_defisit_ton"],
        ["1171", "CBM-KRT", "2026-11"],
      ),
      SPESIFIKASI_IMPOR["neraca-wilayah"],
    );
    assert.ok(h.ok);
    assert.deepEqual(h.baris, [
      {
        kabupaten_kode: "1171",
        komoditas_kode: "CBM-KRT",
        periode: "2026-11",
        surplus_defisit_ton: "",
      },
    ]);
  });

  it("kolom wajib yang hilang ditolak dengan daftar header terbaca", () => {
    const h = susunBaris(
      matriks(["wilayah_kode", "periode", "ihk"], ["11", "2026-11", "1"]),
      INFLASI,
    );
    assert.equal(h.ok, false);
    assert.match(
      !h.ok ? h.pesan : "",
      /Kolom wajib tidak ada: inflasi_mtm, inflasi_yoy, inflasi_ytd\. Header terbaca: wilayah_kode, periode, ihk\./,
    );
  });

  it("kolom ganda setelah normalisasi ditolak", () => {
    const h = susunBaris(
      matriks([...kolomJenis(INFLASI), "Inflasi YoY"], []),
      INFLASI,
    );
    assert.equal(h.ok, false);
    assert.match(!h.ok ? h.pesan : "", /Kolom ganda di header: inflasi_yoy/);
  });

  it("header kosong atau tanpa baris data ditolak", () => {
    const a = susunBaris([], INFLASI);
    assert.match(!a.ok ? a.pesan : "", /Baris 1 harus berisi nama kolom/);
    const b = susunBaris(matriks(["", " "], kolomJenis(INFLASI)), INFLASI);
    assert.match(!b.ok ? b.pesan : "", /Baris 1 harus berisi nama kolom/);
    const c = susunBaris(
      matriks([...kolomJenis(INFLASI)], ["", ""], []),
      INFLASI,
    );
    assert.match(!c.ok ? c.pesan : "", /tidak berisi baris data/);
  });

  it("baris kosong di akhir dibuang, di tengah dipertahankan agar nomor baris cocok", () => {
    const isi = ["11", "2026-11", "1", "1", "1", "1"];
    const h = susunBaris(
      matriks(
        [...kolomJenis(INFLASI)],
        isi,
        ["", "", "", "", "", ""],
        isi,
        [""],
        [],
      ),
      INFLASI,
    );
    assert.ok(h.ok);
    assert.equal(h.baris.length, 3);
    assert.equal(h.baris[1].wilayah_kode, "");
  });

  it(`maksimal ${MAKS_BARIS_IMPOR} baris data dengan pesan yang jelas`, () => {
    const isi = ["11", "2026-11", "1", "1", "1", "1"];
    const pas = susunBaris(
      [
        [...kolomJenis(INFLASI)],
        ...Array.from({ length: MAKS_BARIS_IMPOR }, () => isi),
      ],
      INFLASI,
    );
    assert.ok(pas.ok);
    assert.equal(pas.baris.length, MAKS_BARIS_IMPOR);
    const lebih = susunBaris(
      [
        [...kolomJenis(INFLASI)],
        ...Array.from({ length: MAKS_BARIS_IMPOR + 1 }, () => isi),
      ],
      INFLASI,
    );
    assert.equal(lebih.ok, false);
    assert.equal(
      !lebih.ok ? lebih.pesan : "",
      "Berkas berisi 5.001 baris data; maksimal 5.000 baris per impor. Pecah menjadi beberapa berkas.",
    );
  });
});

describe("sel XLSX", () => {
  it("tanggal menjadi YYYY-MM-DD menurut UTC", () => {
    assert.equal(selXlsxKeTeks(new Date(Date.UTC(2026, 10, 1))), "2026-11-01");
    assert.equal(selXlsxKeTeks(new Date(Number.NaN)), "");
  });

  it("angka dikirim sebagai teksnya; null jadi kosong; teks di-trim", () => {
    assert.equal(selXlsxKeTeks("108.52"), "108.52");
    assert.equal(selXlsxKeTeks(1250000000), "1250000000");
    assert.equal(selXlsxKeTeks(null), "");
    assert.equal(selXlsxKeTeks(undefined), "");
    assert.equal(selXlsxKeTeks("  Operasi pasar "), "Operasi pasar");
    assert.equal(selXlsxKeTeks(true), "TRUE");
  });

  it("ekor presisi biner dirapikan ke 15 digit seperti tampilan Excel", () => {
    assert.equal(rapikanAngkaXlsx("0.30000000000000004"), "0.3");
    assert.equal(rapikanAngkaXlsx("-2.1400000000000001"), "-2.14");
    assert.equal(rapikanAngkaXlsx("1.2345E-5"), "0.000012345");
    assert.equal(rapikanAngkaXlsx("1171"), "1171");
    assert.equal(rapikanAngkaXlsx("0012"), "0012");
    assert.equal(rapikanAngkaXlsx("2026-11"), "2026-11");
    assert.equal(rapikanAngkaXlsx("CBM-KRT"), "CBM-KRT");
  });

  it("membaca lembar pertama XLSX: header, tanggal, angka sebagai teks, sel kosong", async () => {
    const xlsx = Buffer.from(XLSX_CONTOH_BASE64, "base64");
    assert.deepEqual(await bacaXlsx(new Blob([xlsx])), [
      ["Wilayah Kode", "periode", "IHK", "inflasi-yoy"],
      ["11", "2026-11-01", "108.52", "0.3"],
      ["1171", "2026-10", "107.9", ""],
    ]);
  });
});

describe("bacaBerkasImpor", () => {
  it("CSV lengkap menjadi baris siap kirim beserta nama berkasnya", async () => {
    const csv =
      "wilayah_kode;periode;ihk;inflasi_mtm;inflasi_yoy;inflasi_ytd\n11;2026-11;108,52;0,31;2,14;1,97\n";
    const h = await bacaBerkasImpor(berkas(csv, "inflasi-nov.CSV"), INFLASI);
    assert.ok(h.ok);
    assert.equal(h.namaBerkas, "inflasi-nov.CSV");
    assert.deepEqual(h.baris[0], {
      wilayah_kode: "11",
      periode: "2026-11",
      ihk: "108,52",
      inflasi_mtm: "0,31",
      inflasi_yoy: "2,14",
      inflasi_ytd: "1,97",
    });
  });

  it("XLSX dibaca lewat lembar pertama", async () => {
    const xlsx = Buffer.from(XLSX_CONTOH_BASE64, "base64");
    const h = await bacaBerkasImpor(berkas(xlsx, "contoh.xlsx"), {
      wajib: ["wilayah_kode", "periode", "ihk"],
      opsional: ["inflasi_yoy"],
    });
    assert.ok(h.ok);
    assert.deepEqual(h.baris, [
      {
        wilayah_kode: "11",
        periode: "2026-11-01",
        ihk: "108.52",
        inflasi_yoy: "0.3",
      },
      {
        wilayah_kode: "1171",
        periode: "2026-10",
        ihk: "107.9",
        inflasi_yoy: "",
      },
    ]);
  });

  it("ekstensi tidak didukung, .xls lama, berkas kosong, dan XLSX rusak ditolak dengan pesan", async () => {
    const pesan = async (f: File) => {
      const h = await bacaBerkasImpor(f, INFLASI);
      return h.ok ? "" : h.pesan;
    };
    assert.equal(
      await pesan(berkas("x", "data.txt")),
      "Pilih berkas .csv atau .xlsx.",
    );
    assert.match(
      await pesan(berkas("x", "data.xls")),
      /\.xls lama tidak didukung/,
    );
    assert.equal(await pesan(berkas("", "kosong.csv")), "Berkas kosong.");
    assert.match(
      await pesan(berkas("bukan zip", "rusak.xlsx")),
      /XLSX tidak dapat dibaca/,
    );
    assert.match(await pesan(berkas('a,"b\n', "kutip.csv")), /tidak ditutup/);
  });

  it("jenis berkas dari ekstensi tanpa peka huruf besar", () => {
    assert.equal(jenisBerkas("A.XLSX"), "xlsx");
    assert.equal(jenisBerkas("a.csv"), "csv");
    assert.equal(jenisBerkas("a.csv.txt"), null);
  });
});

describe("templatCsv", () => {
  it("header dan satu baris contoh, titik koma dan BOM; setiap jenis memuat semua kolomnya", () => {
    const isi = templatCsv(kolomJenis(INFLASI), INFLASI.contoh);
    assert.equal(
      isi,
      "\uFEFFwilayah_kode;periode;ihk;inflasi_mtm;inflasi_yoy;inflasi_ytd\r\n11;2026-11;108,52;0,31;2,14;1,97\r\n",
    );
    for (const spek of Object.values(SPESIFIKASI_IMPOR)) {
      const [header, contoh] = uraiCsv(
        templatCsv(kolomJenis(spek), spek.contoh),
      );
      assert.deepEqual(header, kolomJenis(spek), spek.jenis);
      assert.ok(
        contoh.every((v) => v !== ""),
        `${spek.jenis}: contoh lengkap`,
      );
      // Templat yang diunggah ulang lolos pemeriksaan struktur.
      assert.ok(susunBaris([header, contoh], spek).ok, spek.jenis);
    }
  });

  it("sel yang berisi pemisah atau kutip diberi kutip", () => {
    assert.equal(
      templatCsv(["a", "b"], { a: 'x;"y"', b: "z" }),
      '\uFEFFa;b\r\n"x;""y""";z\r\n',
    );
  });
});

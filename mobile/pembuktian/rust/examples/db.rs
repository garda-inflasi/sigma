//! B5 di mesin ini: berkas tidak terbaca tanpa kunci, dan teks isinya tidak ada di berkas.
use garda_bukti::simpanan::Simpanan;
fn main() {
    let f = std::env::temp_dir().join(format!("bukti-{}.db", std::process::id()));
    let (benar, salah) = ("ab".repeat(32), "cd".repeat(32));
    let db = Simpanan::buka(&f, &benar).expect("buka");
    println!("cipher {}", db.versi_cipher());
    db.simpan("id-1", "PENANDA-RAHASIA-63000").expect("simpan");
    drop(db);
    println!("kunci salah: {:?}", Simpanan::buka(&f, &salah).err());
    println!("kunci benar: {:?}", Simpanan::buka(&f, &benar).and_then(|d| d.menunggu()));
    let isi = std::fs::read(&f).expect("baca");
    let ada = |t: &[u8]| isi.windows(t.len()).any(|w| w == t);
    println!("kepala SQLite {} | penanda {}", ada(b"SQLite format 3"), ada(b"PENANDA-RAHASIA"));
    let _ = std::fs::remove_file(&f);
}

//! B6 di mesin ini: `cek <basis>` meminta versi aplikasi lewat klien yang sama dengan aplikasi.
#[tokio::main(flavor = "current_thread")]
async fn main() {
    let basis = std::env::args().nth(1).expect("basis");
    let f = std::env::temp_dir().display().to_string();
    let inti = garda_bukti::inti::Inti::bersama(basis.clone(), f, "android".into(), uuid::Uuid::new_v4().to_string());
    println!("{basis} -> {:?}", inti.expect("klien").cek_jaringan().await);
}

//! Interventions against PostgreSQL: card creation, moves with their permissions, tiered approval and bulk actions.

use chrono::{Duration, Utc};
use kernel::{KernelError, Principal};
use postgres_primary::{
    AksiKartu, CakupanPeran, KartuBaru, Pelaku, PgConfig, PgOps1116, PgSecondaryOps, connect_pool, verify_audit_chain_live,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use testkit::InfraConfig;
use uuid::Uuid;

const KELOLA: &str = "intervensi.kelola";
const SETUJUI: &str = "intervensi.setujui";
const FISKAL: &str = "intervensi.setujui_fiskal";

async fn orang(pool: &PgPool, nama: &str, peran: &str, izin: &[&str]) -> Pelaku {
    let id = Uuid::new_v4();
    let lapis = match peran {
        "ADMIN_SISTEM" => "SISTEM",
        "MANAJER_PROGRAM" => "MANAJERIAL",
        _ => "STRATEGIS",
    };
    sqlx::query(
        "INSERT INTO pengguna (id, nama, email, password_hash, peran, lapis, status, lembaga)
         VALUES ($1, $2, $3, 'x', $4::peran, $5::lapis, 'AKTIF', 'Uji Intervensi')",
    )
    .bind(id)
    .bind(nama)
    .bind(format!("int-{id}@gardainflasi.local"))
    .bind(peran)
    .bind(lapis)
    .execute(pool)
    .await
    .unwrap();
    Pelaku {
        id,
        cakupan: PgSecondaryOps::new(pool.clone()).load_cakupan_from_db(id).await.unwrap(),
        principal: Principal {
            user_id: id.to_string(),
            role: peran.into(),
            permissions: izin.iter().map(|i| i.to_string()).collect(),
            session_id: None,
            password_change_required: false,
            mfa_setup_required: false,
            impersonation: None,
            authenticated_at: Utc::now(),
        },
    }
}

fn dilarang<T: std::fmt::Debug>(r: Result<T, KernelError>) -> bool {
    matches!(r, Err(KernelError::Forbidden(_)))
}

fn bentrok<T: std::fmt::Debug>(r: Result<T, KernelError>) -> bool {
    matches!(r, Err(KernelError::Conflict(_)))
}

async fn kartu(ops: &PgOps1116, id: Uuid) -> Value {
    let id = id.to_string();
    ops.intervensi_daftar(Some("TEKANAN"), None, None).await.unwrap().into_iter().find(|k| k["id"] == json!(id)).unwrap()
}

#[tokio::test]
async fn a_card_goes_through_the_board_only_with_the_right_people() {
    let Some(url) = InfraConfig::from_env().postgres_url else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return;
    };
    let pool = connect_pool(&PgConfig::new(url)).await.unwrap();
    let ops = PgOps1116::new(pool.clone());
    let manajer = orang(&pool, "Uji Manajer", "MANAJER_PROGRAM", &[KELOLA]).await;
    let dewan = orang(&pool, "Uji Dewan", "STRATEGIS_BI", &[SETUJUI]).await;
    let kanwil = orang(&pool, "Uji Kanwil", "STRATEGIS_DJPB", &[FISKAL]).await;
    let admin = orang(&pool, "Uji Admin", "ADMIN_SISTEM", &[KELOLA, SETUJUI, FISKAL]).await;
    let komoditas: String = sqlx::query_scalar("SELECT kode FROM komoditas ORDER BY kode LIMIT 1").fetch_one(&pool).await.unwrap();
    let baru = |judul: &str| KartuBaru {
        siklus: "TEKANAN".into(),
        judul: judul.into(),
        deskripsi: String::new(),
        komoditas_kode: komoditas.clone(),
        kabupaten_kode: "1171".into(),
        prioritas: "SEDANG".into(),
        tenggat: Utc::now() + Duration::days(3),
        ews_alert_id: None,
        penanggung_jawab: vec![dewan.id],
    };

    // The card keeps what the form sent and starts in the first stage.
    let k = ops.intervensi_buat(&manajer, &baru("Uji kartu satu")).await.unwrap();
    assert_eq!(k["tahap"], json!("t-ews"));
    let id: Uuid = k["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(ops.resolve_intervensi_id(k["kode"].as_str().unwrap()).await.unwrap(), Some(id));
    let isi = kartu(&ops, id).await;
    assert_eq!(isi["penanggung_jawab"], json!([{ "id": dewan.id, "nama": "Uji Dewan" }]));
    assert!(isi["tenggat"].as_str().unwrap().starts_with(&(Utc::now() + Duration::days(3)).format("%Y-%m-%d").to_string()));
    let mut asing = baru("Uji asing");
    asing.penanggung_jawab = vec![Uuid::new_v4()];
    assert!(matches!(ops.intervensi_buat(&manajer, &asing).await, Err(KernelError::Validation(_))));
    let dua: Uuid = ops.intervensi_buat(&manajer, &baru("Uji kartu dua")).await.unwrap()["id"].as_str().unwrap().parse().unwrap();

    // Two people move the version they saw: one wins. The place in the column is kept.
    let (a, b) = tokio::join!(
        ops.intervensi_pindah(&manajer, id, "t-verifikasi", 0, 1),
        ops.intervensi_pindah(&admin, id, "t-verifikasi", 0, 1),
    );
    assert_eq!((a.is_ok() as u8 + b.is_ok() as u8, bentrok(a) as u8 + bentrok(b) as u8), (1, 1));
    ops.intervensi_pindah(&manajer, dua, "t-verifikasi", 0, 1).await.unwrap();
    assert_eq!(kartu(&ops, dua).await["urutan"], json!(0));
    assert_eq!(kartu(&ops, id).await["urutan"], json!(1), "the first card makes room");

    // Nobody passes an approval stage without its permission, and an administrator not even with it.
    assert!(dilarang(ops.intervensi_pindah(&manajer, id, "t-petakan", 0, 2).await));
    assert!(dilarang(ops.intervensi_pindah(&manajer, id, "t-logistik", 0, 2).await));
    assert!(dilarang(ops.intervensi_pindah(&admin, id, "t-petakan", 0, 2).await));
    let luar = Pelaku { cakupan: CakupanPeran::from_role("OPS_KOORDINATOR", Some("1172".into()), manajer.id), ..manajer.clone() };
    assert!(matches!(ops.intervensi_pindah(&luar, id, "t-ews", 0, 2).await, Err(KernelError::NotFound(_))));

    // Approval up to the fiscal stage: three steps, three different people, and then the card moves by itself.
    assert!(matches!(ops.intervensi_ajukan(&manajer, id, "t-ews", "").await, Err(KernelError::Validation(_))));
    let p = ops.intervensi_ajukan(&manajer, id, "t-fiskal", "mohon ditinjau").await.unwrap();
    let izin: Vec<_> = p["langkah"].as_array().unwrap().iter().map(|l| l["izin_dibutuhkan"].as_str().unwrap()).collect();
    assert_eq!(izin, [SETUJUI, SETUJUI, FISKAL]);
    assert_eq!((&p["kartu_judul"], &p["diajukan_oleh_nama"]), (&json!("Uji kartu satu"), &json!("Uji Manajer")));
    let pid: i64 = p["id"].as_str().unwrap().parse().unwrap();
    assert!(bentrok(ops.intervensi_ajukan(&manajer, id, "t-petakan", "").await), "one open request per card");
    let pengaju = Pelaku { principal: admin.principal.clone(), ..manajer.clone() };
    assert!(dilarang(ops.intervensi_putus(&pengaju, pid, true, "").await), "the submitter may not decide");
    assert!(dilarang(ops.intervensi_putus(&kanwil, pid, true, "").await), "not the permission of this step");
    let p = ops.intervensi_putus(&dewan, pid, true, "setuju").await.unwrap();
    assert_eq!((&p["status"], &p["langkah_kini"], &p["catatan"]), (&json!("MENUNGGU"), &json!(2), &json!("mohon ditinjau")));
    assert!(dilarang(ops.intervensi_putus(&dewan, pid, true, "").await), "nobody decides twice");
    ops.intervensi_putus(&admin, pid, true, "").await.unwrap();
    assert_eq!(kartu(&ops, id).await["tahap"], json!("t-verifikasi"), "not before the last step");
    let p = ops.intervensi_putus(&kanwil, pid, true, "").await.unwrap();
    assert_eq!((&p["status"], &p["kartu_tahap"]), (&json!("DISETUJUI"), &json!("t-fiskal")));
    assert!(bentrok(ops.intervensi_putus(&kanwil, pid, true, "").await));

    // A refusal needs a reason and leaves the card where it was.
    let pid: i64 = ops.intervensi_ajukan(&manajer, id, "t-selesai", "").await.unwrap()["id"].as_str().unwrap().parse().unwrap();
    assert!(matches!(ops.intervensi_putus(&dewan, pid, false, "").await, Err(KernelError::Validation(_))));
    assert_eq!(ops.intervensi_putus(&dewan, pid, false, "belum lengkap").await.unwrap()["status"], json!("DITOLAK"));
    assert_eq!(kartu(&ops, id).await["tahap"], json!("t-fiskal"));
    let aksi: Vec<_> = ops.intervensi_riwayat(id).await.unwrap().iter().map(|r| r["aksi"].as_str().unwrap().to_string()).collect();
    assert_eq!(aksi, ["BUAT", "PINDAH_TAHAP", "AJUKAN", "SETUJU", "SETUJU", "SETUJU", "PINDAH_TAHAP", "AJUKAN", "TOLAK"]);

    // The final stage closes the card, so nothing in bulk touches it any more.
    let versi = kartu(&ops, id).await["versi"].as_i64().unwrap() as i32;
    ops.intervensi_pindah(&dewan, id, "t-selesai", 0, versi).await.unwrap();
    assert!(kartu(&ops, id).await["selesai_pada"].is_string());
    let h = ops.intervensi_bulk(&manajer, AksiKartu::Eskalasi, &[id, dua, Uuid::new_v4()]).await.unwrap();
    let alasan: Vec<_> = h["hasil"].as_array().unwrap().iter().map(|h| h["alasan"].as_str()).collect();
    assert_eq!((&h["berhasil"], &h["gagal"]), (&json!(1), &json!(2)));
    assert_eq!(alasan, [Some("Kartu sudah selesai"), None, Some("Kartu tidak ditemukan")]);
    let isi = kartu(&ops, dua).await;
    assert_eq!((&isi["prioritas"], isi["dieskalasi_pada"].is_string()), (&json!("TINGGI"), true));
    let tunggu = ops.intervensi_persetujuan(Some("MENUNGGU")).await.unwrap();
    let telaah = tunggu.iter().find(|p| p["intervensi_id"] == json!(dua)).expect("review of the escalation");
    assert_eq!((&telaah["jenis"], &telaah["tahap_tujuan"]), (&json!("ESKALASI"), &Value::Null));
    let pid: i64 = telaah["id"].as_str().unwrap().parse().unwrap();
    ops.intervensi_putus(&dewan, pid, false, "tidak perlu").await.unwrap();
    assert_eq!(kartu(&ops, dua).await["dieskalasi_pada"], Value::Null, "a refused escalation is taken back");
    for harapan in [json!(1), json!(0)] {
        assert_eq!(ops.intervensi_bulk(&manajer, AksiKartu::Tugaskan, &[dua]).await.unwrap()["berhasil"], harapan);
    }

    let ditolak: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_log WHERE entitas = 'intervensi' AND entitas_id = $1 AND hasil = 'DITOLAK'",
    )
    .bind(id.to_string())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(ditolak, 6, "every refusal is on record");
    assert!(verify_audit_chain_live(&pool).await.unwrap().valid);

    sqlx::query("DELETE FROM intervensi WHERE id = ANY($1)").bind(vec![id, dua]).execute(&pool).await.unwrap();
    let semua = vec![manajer.id, dewan.id, kanwil.id, admin.id];
    sqlx::query("DELETE FROM pengguna WHERE id = ANY($1)").bind(semua).execute(&pool).await.unwrap();
}

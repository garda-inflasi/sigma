//! Reads the regional context of a cycle from PostgreSQL: the regency graph (`v_ketetanggaan_wilayah`), road
//! disruptions (`gangguan_jalan`), food balances (`neraca_wilayah`) and cold-storage stock.
//!
//! Every part is optional: a missing view (image rolled out before migration 000146) or an unreadable table
//! is reported in [`RegionContext::warnings`] and the cycle continues without that signal.
//!
//! Seed balances (`neraca_wilayah.sumber = 'DEMO'`) are never read: a cycle is a real output in every data
//! environment, so its features and explanation cards rest on official balances only.

use chrono::{NaiveDate, TimeDelta};
use ml_domain::context::{
    ColdStock, DisruptionLevel, RegionBalance, RegionContext, RegionEdge, RoadDisruption,
};
use sqlx::{PgPool, Row};

/// Days of disruption and balance history read for training features.
const CONTEXT_HISTORY_DAYS: i64 = 400;

async fn edges(pool: &PgPool) -> Result<Vec<RegionEdge>, sqlx::Error> {
    let rows = sqlx::query(
        r#"
        SELECT asal_kode, tujuan_kode, COALESCE(jenis, 'DARAT') AS jenis,
               COALESCE(jarak_km, 0)::float8 AS jarak_km, COALESCE(jam_tempuh, 0)::float8 AS jam_tempuh
        FROM public.v_ketetanggaan_wilayah
        WHERE asal_kode IS NOT NULL AND tujuan_kode IS NOT NULL
        "#,
    )
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|r| {
            Ok(RegionEdge {
                asal: r.try_get("asal_kode")?,
                tujuan: r.try_get("tujuan_kode")?,
                jenis: r.try_get("jenis")?,
                jarak_km: r.try_get("jarak_km")?,
                jam_tempuh: r.try_get("jam_tempuh")?,
            })
        })
        .collect()
}

async fn disruptions(pool: &PgPool, today: NaiveDate) -> Result<Vec<RoadDisruption>, sqlx::Error> {
    // An active disruption is in force until it is closed; a closed one ended at its planned end or when closed.
    let rows = sqlx::query(
        r#"
        SELECT kode, judul, jenis, tingkat, kabupaten_kode, aktif,
               (mulai AT TIME ZONE 'Asia/Jakarta')::date AS mulai,
               CASE WHEN aktif THEN NULL
                    ELSE (LEAST(COALESCE(perkiraan_selesai, diperbarui_pada), diperbarui_pada)
                          AT TIME ZONE 'Asia/Jakarta')::date
               END AS selesai
        FROM public.gangguan_jalan
        WHERE kabupaten_kode IS NOT NULL
          AND (aktif OR diperbarui_pada >= $1::date)
        "#,
    )
    .bind(today - TimeDelta::days(CONTEXT_HISTORY_DAYS))
    .fetch_all(pool)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let tingkat: String = r.try_get("tingkat")?;
        let Some(tingkat) = DisruptionLevel::parse(&tingkat) else {
            continue;
        };
        out.push(RoadDisruption {
            kode: r.try_get("kode")?,
            judul: r.try_get("judul")?,
            jenis: r.try_get("jenis")?,
            tingkat,
            kabupaten_kode: r.try_get("kabupaten_kode")?,
            mulai: r.try_get("mulai")?,
            selesai: r.try_get("selesai")?,
            aktif: r.try_get("aktif")?,
        });
    }
    Ok(out)
}

async fn balances(pool: &PgPool, today: NaiveDate) -> Result<Vec<RegionBalance>, sqlx::Error> {
    let rows = sqlx::query(
        r#"
        SELECT komoditas_kode, kabupaten_kode, periode, surplus_defisit_ton::float8 AS ton,
               delta_harga_pct::float8 AS delta, sumber
        FROM public.neraca_wilayah
        WHERE periode >= $1 AND periode <= $2 AND sumber <> 'DEMO'
        ORDER BY komoditas_kode, kabupaten_kode, periode
        "#,
    )
    .bind(today - TimeDelta::days(CONTEXT_HISTORY_DAYS))
    .bind(today)
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|r| {
            Ok(RegionBalance {
                komoditas_kode: r.try_get("komoditas_kode")?,
                kabupaten_kode: r.try_get("kabupaten_kode")?,
                periode: r.try_get("periode")?,
                surplus_defisit_ton: r.try_get("ton")?,
                delta_harga_pct: r.try_get("delta")?,
                sumber: r.try_get("sumber")?,
            })
        })
        .collect()
}

async fn cold_stock(pool: &PgPool) -> Result<Vec<ColdStock>, sqlx::Error> {
    let rows = sqlx::query(
        r#"
        SELECT s.komoditas_kode, c.kabupaten_kode, SUM(s.volume_ton)::float8 AS ton,
               COUNT(DISTINCT c.id)::int8 AS fasilitas
        FROM public.stok_cold_storage s
        JOIN public.cold_storage c ON c.id = s.cold_storage_id
        WHERE s.status <> 'HABIS' AND s.kedaluwarsa_pada > now() AND s.volume_ton > 0
        GROUP BY s.komoditas_kode, c.kabupaten_kode
        "#,
    )
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|r| {
            let fasilitas: i64 = r.try_get("fasilitas")?;
            Ok(ColdStock {
                komoditas_kode: r.try_get("komoditas_kode")?,
                kabupaten_kode: r.try_get("kabupaten_kode")?,
                volume_ton: r.try_get("ton")?,
                jumlah_fasilitas: u32::try_from(fasilitas).unwrap_or(u32::MAX),
            })
        })
        .collect()
}

/// Read the regional context; each part that cannot be read is left empty and reported.
pub async fn load_region_context(pool: &PgPool, today: NaiveDate) -> RegionContext {
    let mut ctx = RegionContext::default();
    let mut warnings = Vec::new();
    match edges(pool).await {
        Ok(v) => ctx.edges = v,
        Err(e) => warnings.push(note("ketetanggaan", e)),
    }
    match disruptions(pool, today).await {
        Ok(v) => ctx.disruptions = v,
        Err(e) => warnings.push(note("gangguan_jalan", e)),
    }
    match balances(pool, today).await {
        Ok(v) => ctx.balances = v,
        Err(e) => warnings.push(note("neraca_wilayah", e)),
    }
    match cold_stock(pool).await {
        Ok(v) => ctx.cold_stock = v,
        Err(e) => warnings.push(note("stok_cold_storage", e)),
    }
    ctx.warnings = warnings;
    ctx
}

/// Log the driver error and return an operator-facing note without driver details.
fn note(part: &str, e: sqlx::Error) -> String {
    tracing::warn!(part, error = %e, "konteks wilayah tidak terbaca; siklus lanjut tanpa sinyal ini");
    format!("{part} tidak terbaca; sinyal ini tidak dipakai pada siklus ini")
}

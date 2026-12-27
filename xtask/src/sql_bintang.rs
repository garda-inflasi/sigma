//! R7: queries name their columns. `SELECT *`, `SELECT alias.*` and `RETURNING *` change meaning with the schema.
//!
//! The files that broke the rule before it existed are listed with their count in [`DAFTAR_LAMA`]. A count may
//! only go down, and the list must follow it, so a removed violation leaves no room for a new one.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

const DAFTAR_LAMA: &str = "xtask/r7-pelanggaran-lama.txt";
const AKAR: &[&str] = &["apps", "crates", "db"];
const LEWATI: &[&str] = &["node_modules", "target", ".next", ".venv", ".git"];

/// Text without `//` and `--` comment lines, where prose may mention the pattern.
fn tanpa_komentar(isi: &str) -> String {
    isi.lines()
        .filter(|b| !b.trim_start().starts_with("//") && !b.trim_start().starts_with("--"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn is_nama(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// Position after `*` or `alias.*` that starts at `i`, if there is one.
fn bintang(b: &[u8], i: usize) -> bool {
    if b.get(i) == Some(&b'*') {
        return true;
    }
    let akhir = b[i..]
        .iter()
        .position(|c| !is_nama(*c))
        .map_or(b.len(), |n| i + n);
    akhir > i && b[akhir..].starts_with(b".*")
}

fn lewati_spasi(b: &[u8], mut i: usize) -> usize {
    // A backslash continues a Rust string on the next line.
    while b.get(i).is_some_and(|c| c.is_ascii_whitespace() || *c == b'\\') {
        i += 1;
    }
    i
}

/// Number of `SELECT`/`RETURNING` lists in `isi` that contain `*` or `alias.*`.
pub fn hitung(isi: &str) -> usize {
    let teks = tanpa_komentar(isi).to_ascii_uppercase();
    let b = teks.as_bytes();
    let mut n = 0;
    for kata in ["SELECT", "RETURNING"] {
        for (awal, _) in teks.match_indices(kata) {
            let mut i = awal + kata.len();
            if (awal > 0 && is_nama(b[awal - 1])) || b.get(i).is_some_and(|c| is_nama(*c)) {
                continue;
            }
            i = lewati_spasi(b, i);
            for awalan in ["DISTINCT", "ALL"] {
                if b[i..].starts_with(awalan.as_bytes())
                    && !b.get(i + awalan.len()).is_some_and(|c| is_nama(*c))
                {
                    i = lewati_spasi(b, i + awalan.len());
                }
            }
            n += usize::from(ada_bintang(b, i));
        }
    }
    n
}

/// Walk one column list from `i`: each item at bracket depth zero, until `FROM`, the end of the statement or string.
fn ada_bintang(b: &[u8], mut i: usize) -> bool {
    let (mut dalam, mut awal_item) = (0_usize, true);
    while let Some(&c) = b.get(i) {
        if awal_item {
            i = lewati_spasi(b, i);
            if bintang(b, i) {
                return true;
            }
            awal_item = false;
            continue;
        }
        match c {
            b'(' => dalam += 1,
            b')' if dalam == 0 => return false,
            b')' => dalam -= 1,
            b',' if dalam == 0 => awal_item = true,
            b';' | b'"' if dalam == 0 => return false,
            b'F' if dalam == 0
                && b[i..].starts_with(b"FROM")
                && !is_nama(b[i - 1])
                && !b.get(i + 4).is_some_and(|c| is_nama(*c)) =>
            {
                return false;
            }
            _ => {}
        }
        i += 1;
    }
    false
}

fn kumpulkan(folder: &Path, akar: &Path, hasil: &mut BTreeMap<String, usize>) -> Result<(), String> {
    let isi = fs::read_dir(folder).map_err(|e| format!("gagal membaca {}: {e}", folder.display()))?;
    for item in isi {
        let jalur = item.map_err(|e| e.to_string())?.path();
        let nama = jalur.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        if jalur.is_symlink() {
            continue; // `crates/pg-shared/migrations` is `db/migrations`, which is read itself.
        }
        if jalur.is_dir() {
            if !LEWATI.contains(&nama) {
                kumpulkan(&jalur, akar, hasil)?;
            }
        } else if matches!(jalur.extension().and_then(|e| e.to_str()), Some("rs" | "sql")) {
            let teks =
                fs::read_to_string(&jalur).map_err(|e| format!("gagal membaca {}: {e}", jalur.display()))?;
            let n = hitung(&teks);
            if n > 0 {
                let relatif = jalur
                    .strip_prefix(akar)
                    .unwrap_or(&jalur)
                    .to_string_lossy()
                    .replace('\\', "/");
                hasil.insert(relatif, n);
            }
        }
    }
    Ok(())
}

fn baca_daftar(teks: &str) -> Result<BTreeMap<String, usize>, String> {
    teks.lines()
        .map(str::trim)
        .filter(|b| !b.is_empty() && !b.starts_with('#'))
        .map(|b| {
            b.split_once(' ')
                .and_then(|(n, f)| Some((f.trim().to_string(), n.parse().ok()?)))
                .ok_or_else(|| format!("baris tidak dikenal di {DAFTAR_LAMA}: {b}"))
        })
        .collect()
}

fn bandingkan(ada: &BTreeMap<String, usize>, lama: &BTreeMap<String, usize>) -> Vec<String> {
    let mut salah = Vec::new();
    for (berkas, n) in ada {
        let batas = lama.get(berkas).copied().unwrap_or(0);
        if *n > batas {
            salah.push(format!(
                "[FAIL] R7 {berkas}: {n} kueri memakai `*` (batas {batas}); sebutkan kolomnya"
            ));
        }
    }
    for (berkas, batas) in lama {
        let n = ada.get(berkas).copied().unwrap_or(0);
        if n < *batas {
            salah.push(format!(
                "[FAIL] R7 {berkas}: tinggal {n}, daftar masih {batas}; kecilkan di {DAFTAR_LAMA}"
            ));
        }
    }
    salah
}

pub fn periksa(akar: &Path) -> Result<Vec<String>, String> {
    let mut ada = BTreeMap::new();
    for folder in AKAR {
        kumpulkan(&akar.join(folder), akar, &mut ada)?;
    }
    let teks = fs::read_to_string(akar.join(DAFTAR_LAMA))
        .map_err(|e| format!("gagal membaca {DAFTAR_LAMA}: {e}"))?;
    let salah = bandingkan(&ada, &baca_daftar(&teks)?);
    if salah.is_empty() {
        println!(
            "[OK]   R7 ({} pelanggaran lama di {} berkas)",
            ada.values().sum::<usize>(),
            ada.len()
        );
    } else {
        for (berkas, n) in &ada {
            eprintln!("       {n} {berkas}");
        }
    }
    Ok(salah)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn star_columns_are_found() {
        for buruk in [
            "SELECT * FROM a",
            "select\n   * from a",
            "SELECT DISTINCT a.* FROM a",
            "SELECT a.id, b.* FROM a",
            "SELECT coalesce(a.x, 1), b.* FROM a",
            "INSERT INTO a VALUES (1) RETURNING *",
            "UPDATE a SET x = 1 RETURNING a.*",
            "SELECT \\\n * FROM a",
        ] {
            assert_eq!(hitung(buruk), 1, "{buruk}");
        }
        assert_eq!(hitung("SELECT x FROM (SELECT * FROM a) t"), 1);
    }

    #[test]
    fn counts_products_and_prose_are_not_star_columns() {
        for baik in [
            "SELECT COUNT(*) FROM a",
            "SELECT a.x * 2, count(*) FILTER (WHERE b) FROM a",
            "SELECT id FROM a WHERE x IN (SELECT y FROM b)",
            "INSERT INTO a VALUES (1) RETURNING id",
            "// SELECT * is not allowed",
            "-- SELECT * FROM a",
            "tokio::select! { a = b => {} }",
        ] {
            assert_eq!(hitung(baik), 0, "{baik}");
        }
    }

    #[test]
    fn the_list_of_old_violations_only_shrinks() {
        let peta = |v: &[(&str, usize)]| {
            v.iter()
                .map(|(f, n)| ((*f).to_string(), *n))
                .collect::<BTreeMap<_, _>>()
        };
        let lama = peta(&[("a.rs", 2)]);
        assert!(bandingkan(&peta(&[("a.rs", 2)]), &lama).is_empty());
        assert_eq!(bandingkan(&peta(&[("a.rs", 3)]), &lama).len(), 1);
        assert_eq!(bandingkan(&peta(&[("a.rs", 1)]), &lama).len(), 1);
        assert_eq!(bandingkan(&peta(&[("a.rs", 2), ("b.rs", 1)]), &lama).len(), 1);
    }

    #[test]
    fn a_new_query_with_a_star_fails_the_check() {
        let akar = std::env::temp_dir().join(format!("uji-r7-{}", std::process::id()));
        for folder in AKAR {
            fs::create_dir_all(akar.join(folder)).unwrap();
        }
        fs::create_dir_all(akar.join("xtask")).unwrap();
        fs::write(akar.join(DAFTAR_LAMA), "# kosong\n").unwrap();
        fs::write(akar.join("crates/a.rs"), "let q = \"SELECT id FROM t\";").unwrap();
        assert!(periksa(&akar).unwrap().is_empty());
        fs::write(akar.join("crates/a.rs"), "let q = \"SELECT * FROM t\";").unwrap();
        let salah = periksa(&akar).unwrap();
        fs::remove_dir_all(&akar).unwrap();
        assert_eq!(salah.len(), 1);
        assert!(salah[0].contains("R7 crates/a.rs"));
    }
}

//! Commodity codes of published ML cycles against the codes of the master table.
//!
//! The crawler catalog names some products differently from `public.komoditas`, and carries a few the master does
//! not have. Every reader goes through this table, so a code always means one product on every screen.

/// (code in the cycle, code shown to users, name when the master table has no such product)
const PETA: &[(&str, &str, Option<&str>)] = &[
    ("BRS-PRE", "BRS-PRM", None),
    ("CBR-MRH", "CBR-RWT", None),
    ("DGG-AYM", "DAG-AYM", None),
    ("DGG-SPI", "DAG-SPI", None),
    ("TLR-AYM", "TLR", None),
    // The sources quote packaged cooking oil; the master `MYK` is bulk oil, and the two prices must not be mixed.
    ("MYK", "MYK-KMS", Some("Minyak goreng kemasan")),
    ("CBM-BSR", "CBM-BSR", Some("Cabai merah besar")),
    ("CBR-HJU", "CBR-HJU", Some("Cabai rawit hijau")),
];

/// Code shown to users for a commodity of a published cycle.
pub fn kode_tampilan(kode_ml: &str) -> &str {
    PETA.iter().find(|(ml, ..)| *ml == kode_ml).map_or(kode_ml, |(_, kode, _)| kode)
}

/// Code used in the published cycles for a user-facing code; `None` when that product has no published series.
pub fn kode_siklus(kode: &str) -> Option<&str> {
    match PETA.iter().find(|(_, tampil, _)| *tampil == kode) {
        Some((ml, ..)) => Some(ml),
        None if PETA.iter().any(|(ml, ..)| *ml == kode) => None,
        None => Some(kode),
    }
}

/// Codes that differ, as (code in the cycle, code shown to users), for queries that translate inside the database.
pub fn pasangan() -> impl Iterator<Item = (&'static str, &'static str)> {
    PETA.iter().map(|(ml, tampil, _)| (*ml, *tampil))
}

/// Name of a user-facing code that the master table does not know.
pub fn nama_di_luar_master(kode: &str) -> Option<&'static str> {
    PETA.iter().find(|(_, tampil, _)| *tampil == kode).and_then(|(.., nama)| *nama)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_round_trip_and_bulk_oil_is_not_packaged_oil() {
        for (ml, tampil) in [("TLR-AYM", "TLR"), ("CBM-KRT", "CBM-KRT"), ("MYK", "MYK-KMS"), ("CBR-HJU", "CBR-HJU")] {
            assert_eq!(kode_tampilan(ml), tampil);
            assert_eq!(kode_siklus(tampil), Some(ml));
        }
        assert_eq!(kode_siklus("MYK"), None);
        assert_eq!(nama_di_luar_master("MYK-KMS"), Some("Minyak goreng kemasan"));
        assert_eq!(nama_di_luar_master("TLR"), None);
    }
}

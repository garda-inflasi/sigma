//! Canonical Aceh regency codes, commodities, and external source alias mappings.

pub const BPS_ACEH_PROVINCE_CODE: &str = "11";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CommoditySpec {
    pub code: &'static str,
    pub name: &'static str,
    pub unit: &'static str,
    pub reference_price: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RegencySpec {
    pub code: &'static str,
    pub name: &'static str,
    pub lat: f64,
    pub lon: f64,
}

/// Normalize display labels into single-spaced lowercase tokens.
pub fn normalize_alias(raw: &str) -> String {
    raw.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

pub const COMMODITIES: &[CommoditySpec] = &[
    CommoditySpec { code: "BRS-PRE", name: "Beras Premium", unit: "Rp/kg", reference_price: 15_900.0 },
    CommoditySpec { code: "BRS-MED", name: "Beras Medium", unit: "Rp/kg", reference_price: 13_900.0 },
    CommoditySpec { code: "CBM-KRT", name: "Cabai Merah Keriting", unit: "Rp/kg", reference_price: 50_000.0 },
    CommoditySpec { code: "CBM-BSR", name: "Cabai Merah Besar", unit: "Rp/kg", reference_price: 50_000.0 },
    CommoditySpec { code: "CBR-MRH", name: "Cabai Rawit Merah", unit: "Rp/kg", reference_price: 55_000.0 },
    CommoditySpec { code: "CBR-HJU", name: "Cabai Rawit Hijau", unit: "Rp/kg", reference_price: 50_000.0 },
    CommoditySpec { code: "BWM", name: "Bawang Merah", unit: "Rp/kg", reference_price: 40_000.0 },
    CommoditySpec { code: "BWP", name: "Bawang Putih", unit: "Rp/kg", reference_price: 42_000.0 },
    CommoditySpec { code: "MYK", name: "Minyak Goreng", unit: "Rp/liter", reference_price: 17_000.0 },
    CommoditySpec { code: "DGG-AYM", name: "Daging Ayam Ras", unit: "Rp/kg", reference_price: 33_000.0 },
    CommoditySpec { code: "DGG-SPI", name: "Daging Sapi", unit: "Rp/kg", reference_price: 145_000.0 },
    CommoditySpec { code: "TLR-AYM", name: "Telur Ayam Ras", unit: "Rp/kg", reference_price: 29_500.0 },
    CommoditySpec { code: "GLA", name: "Gula Pasir", unit: "Rp/kg", reference_price: 18_000.0 },
    CommoditySpec { code: "TMT", name: "Tomat", unit: "Rp/kg", reference_price: 12_000.0 },
];

pub fn commodity_by_code(code: &str) -> Option<&'static CommoditySpec> {
    COMMODITIES.iter().find(|c| c.code == code)
}

/// Code of the same product in the application master table (`public.komoditas`).
///
/// `None` when the master has no such product. `MYK` is one of those: the sources quote packaged cooking oil
/// here, the master `MYK` is bulk oil, and the two prices must not be mixed.
pub fn master_commodity_code(crawler_code: &str) -> Option<&'static str> {
    Some(match crawler_code {
        "BRS-PRE" => "BRS-PRM",
        "BRS-MED" => "BRS-MED",
        "CBM-KRT" => "CBM-KRT",
        "CBR-MRH" => "CBR-RWT",
        "BWM" => "BWM",
        "BWP" => "BWP",
        "DGG-AYM" => "DAG-AYM",
        "DGG-SPI" => "DAG-SPI",
        "TLR-AYM" => "TLR",
        "GLA" => "GLA",
        "TMT" => "TMT",
        _ => return None,
    })
}

pub const REGENCIES: &[RegencySpec] = &[
    RegencySpec { code: "1101", name: "Kab. Simeulue", lat: 2.48, lon: 96.36 },
    RegencySpec { code: "1102", name: "Kab. Aceh Singkil", lat: 2.28, lon: 97.79 },
    RegencySpec { code: "1103", name: "Kab. Aceh Selatan", lat: 3.25, lon: 97.18 },
    RegencySpec { code: "1104", name: "Kab. Aceh Tenggara", lat: 3.49, lon: 97.81 },
    RegencySpec { code: "1105", name: "Kab. Aceh Timur", lat: 4.96, lon: 97.76 },
    RegencySpec { code: "1106", name: "Kab. Aceh Tengah", lat: 4.63, lon: 96.84 },
    RegencySpec { code: "1107", name: "Kab. Aceh Barat", lat: 4.14, lon: 96.13 },
    RegencySpec { code: "1108", name: "Kab. Aceh Besar", lat: 5.38, lon: 95.52 },
    RegencySpec { code: "1109", name: "Kab. Pidie", lat: 5.38, lon: 95.96 },
    RegencySpec { code: "1110", name: "Kab. Bireuen", lat: 5.20, lon: 96.70 },
    RegencySpec { code: "1111", name: "Kab. Aceh Utara", lat: 5.14, lon: 97.27 },
    RegencySpec { code: "1112", name: "Kab. Aceh Barat Daya", lat: 3.74, lon: 96.84 },
    RegencySpec { code: "1113", name: "Kab. Gayo Lues", lat: 3.98, lon: 97.35 },
    RegencySpec { code: "1114", name: "Kab. Aceh Tamiang", lat: 4.29, lon: 98.06 },
    RegencySpec { code: "1115", name: "Kab. Nagan Raya", lat: 4.18, lon: 96.38 },
    RegencySpec { code: "1116", name: "Kab. Aceh Jaya", lat: 4.65, lon: 95.59 },
    RegencySpec { code: "1117", name: "Kab. Bener Meriah", lat: 4.73, lon: 96.87 },
    RegencySpec { code: "1118", name: "Kab. Pidie Jaya", lat: 5.22, lon: 96.25 },
    RegencySpec { code: "1171", name: "Kota Banda Aceh", lat: 5.55, lon: 95.32 },
    RegencySpec { code: "1172", name: "Kota Sabang", lat: 5.89, lon: 95.32 },
    RegencySpec { code: "1173", name: "Kota Langsa", lat: 4.47, lon: 97.96 },
    RegencySpec { code: "1174", name: "Kota Lhokseumawe", lat: 5.18, lon: 97.15 },
    RegencySpec { code: "1175", name: "Kota Subulussalam", lat: 2.64, lon: 98.00 },
];

pub fn regency_by_code(code: &str) -> Option<&'static RegencySpec> {
    REGENCIES.iter().find(|r| r.code == code)
}

pub const PIHPS_COMMODITIES: &[(&str, &str)] = &[
    ("beras kualitas super i", "BRS-PRE"),
    ("beras kualitas medium i", "BRS-MED"),
    ("daging ayam ras segar", "DGG-AYM"),
    ("daging sapi kualitas 1", "DGG-SPI"),
    ("telur ayam ras segar", "TLR-AYM"),
    ("bawang merah ukuran sedang", "BWM"),
    ("bawang putih ukuran sedang", "BWP"),
    ("cabai merah besar", "CBM-BSR"),
    ("cabai merah keriting", "CBM-KRT"),
    ("cabai rawit hijau", "CBR-HJU"),
    ("cabai rawit merah", "CBR-MRH"),
    ("minyak goreng kemasan bermerk 1", "MYK"),
    ("minyak goreng kemasan bermerek 1", "MYK"),
    ("gula pasir lokal", "GLA"),
];

pub const PIHPS_COMMODITY_CODES: &[&str] = &[
    "BRS-PRE", "BRS-MED", "DGG-AYM", "DGG-SPI", "TLR-AYM", "BWM", "BWP", "CBM-BSR", "CBM-KRT",
    "CBR-HJU", "CBR-MRH", "MYK", "GLA",
];

pub fn pihps_commodity_code(alias: &str) -> Option<&'static str> {
    PIHPS_COMMODITIES
        .iter()
        .find(|(k, _)| *k == alias)
        .map(|(_, v)| *v)
}

pub const PIHPS_IGNORED_ROWS: &[&str] = &[
    "beras",
    "beras kualitas bawah i",
    "beras kualitas bawah ii",
    "beras kualitas medium ii",
    "beras kualitas super ii",
    "daging ayam",
    "daging sapi",
    "daging sapi kualitas 2",
    "telur ayam",
    "bawang merah",
    "bawang putih",
    "cabai merah",
    "cabai rawit",
    "minyak goreng",
    "minyak goreng curah",
    "minyak goreng kemasan bermerk 2",
    "minyak goreng kemasan bermerek 2",
    "gula pasir",
    "gula pasir kualitas premium",
];

pub const PIHPS_REGIONS: &[(i32, &str)] = &[
    (1, "1171"),
    (2, "1174"),
    (3, "1107"),
    (476, "1117"),
    (477, "1112"),
    (478, "1104"),
    (479, "1105"),
    (480, "1173"),
    (481, "1118"),
    (482, "1116"),
    (483, "1110"),
    (484, "1106"),
    (485, "1111"),
    (486, "1175"),
    (487, "1115"),
    (488, "1114"),
    (489, "1109"),
    (490, "1172"),
    (491, "1101"),
    (492, "1113"),
    (493, "1102"),
    (494, "1103"),
    (495, "1108"),
];

pub fn pihps_regency_id(regency_code: &str) -> Option<i32> {
    PIHPS_REGIONS
        .iter()
        .find(|(_, code)| *code == regency_code)
        .map(|(id, _)| *id)
}

pub const PIHPS_REGENCIES_WITH_DATA: &[&str] = &["1171", "1174", "1107"];

pub const BMKG_REGIONS: &[(&str, &str)] = &[
    ("11.09.02.2001", "1101"),
    ("11.10.04.2001", "1102"),
    ("11.01.08.2001", "1103"),
    ("11.02.04.2001", "1104"),
    ("11.03.03.2001", "1105"),
    ("11.04.17.2001", "1106"),
    ("11.05.01.2001", "1107"),
    ("11.06.03.2001", "1108"),
    ("11.07.16.2001", "1109"),
    ("11.11.13.2001", "1110"),
    ("11.08.02.2001", "1111"),
    ("11.12.02.2001", "1112"),
    ("11.13.01.2001", "1113"),
    ("11.16.05.2001", "1114"),
    ("11.15.01.2003", "1115"),
    ("11.14.01.2001", "1116"),
    ("11.17.05.2001", "1117"),
    ("11.18.01.2001", "1118"),
    ("11.71.01.2001", "1171"),
    ("11.72.01.2007", "1172"),
    ("11.74.03.2001", "1173"),
    ("11.73.01.2002", "1174"),
    ("11.75.01.2001", "1175"),
];

pub fn bmkg_adm4_for_regency(regency_code: &str) -> Option<&'static str> {
    BMKG_REGIONS
        .iter()
        .find(|(_, code)| *code == regency_code)
        .map(|(adm4, _)| *adm4)
}

pub const BAPANAS_COMMODITIES: &[(&str, &str)] = &[
    ("beras premium", "BRS-PRE"),
    ("beras medium", "BRS-MED"),
    ("bawang merah", "BWM"),
    ("bawang putih bonggol", "BWP"),
    ("bawang putih", "BWP"),
    ("cabai merah keriting", "CBM-KRT"),
    ("cabai rawit merah", "CBR-MRH"),
    ("daging sapi murni", "DGG-SPI"),
    ("daging ayam ras", "DGG-AYM"),
    ("telur ayam ras", "TLR-AYM"),
    ("gula konsumsi", "GLA"),
    ("minyak goreng kemasan sederhana", "MYK"),
    ("minyak goreng kemasan", "MYK"),
];

pub fn bapanas_commodity_code(alias: &str) -> Option<&'static str> {
    BAPANAS_COMMODITIES
        .iter()
        .find(|(k, _)| *k == alias)
        .map(|(_, v)| *v)
}

/// SP2KP variant ids (`variant_id`) of the products the crawler has a code for. "Bawang Putih Honan" is the garlic
/// the ministry quotes nationally; "Kemasan Premium" is the packaged oil PIHPS quotes under the same code.
pub const SP2KP_VARIANTS: &[(i64, &str)] = &[
    (52, "BRS-MED"),
    (51, "BRS-PRE"),
    (14, "GLA"),
    (17, "MYK"),
    (19, "DGG-SPI"),
    (27, "DGG-AYM"),
    (25, "TLR-AYM"),
    (2, "CBM-KRT"),
    (9, "CBM-BSR"),
    (10, "CBR-MRH"),
    (13, "BWM"),
    (38, "BWP"),
];

pub fn sp2kp_commodity_code(variant_id: i64) -> Option<&'static str> {
    SP2KP_VARIANTS.iter().find(|(id, _)| *id == variant_id).map(|(_, code)| *code)
}

/// SP2KP `kode_kab_kota` and the BPS code of the same regency, from `/master/api/wilayah/kab-kota/11` by name.
///
/// They look like BPS codes but 15 of the 23 mean another regency: `1105` is Aceh Barat for SP2KP and Aceh Timur for
/// BPS. Never send or store one as the other.
pub const SP2KP_TO_BPS_REGIONS: &[(&str, &str)] = &[
    ("1101", "1103"), // Kab. Aceh Selatan
    ("1102", "1104"), // Kab. Aceh Tenggara
    ("1103", "1105"), // Kab. Aceh Timur
    ("1104", "1106"), // Kab. Aceh Tengah
    ("1105", "1107"), // Kab. Aceh Barat
    ("1106", "1108"), // Kab. Aceh Besar
    ("1107", "1109"), // Kab. Pidie
    ("1108", "1111"), // Kab. Aceh Utara
    ("1109", "1101"), // Kab. Simeulue
    ("1110", "1102"), // Kab. Aceh Singkil
    ("1111", "1110"), // Kab. Bireuen
    ("1112", "1112"), // Kab. Aceh Barat Daya
    ("1113", "1113"), // Kab. Gayo Lues
    ("1114", "1116"), // Kab. Aceh Jaya
    ("1115", "1115"), // Kab. Nagan Raya
    ("1116", "1114"), // Kab. Aceh Tamiang
    ("1117", "1117"), // Kab. Bener Meriah
    ("1118", "1118"), // Kab. Pidie Jaya
    ("1171", "1171"), // Kota Banda Aceh
    ("1172", "1172"), // Kota Sabang
    ("1173", "1174"), // Kota Lhokseumawe
    ("1174", "1173"), // Kota Langsa
    ("1175", "1175"), // Kota Subulussalam
];

pub fn sp2kp_to_bps(sp2kp_code: &str) -> Option<&'static str> {
    SP2KP_TO_BPS_REGIONS.iter().find(|(code, _)| *code == sp2kp_code).map(|(_, bps)| *bps)
}

/// DJPK `(provinsi, pemda)` codes, in the order of the region list on the APBD portal.
///
/// DJPK numbers regions in its own order, unrelated to BPS: `09` is Bireuen and `12` is Kota Banda Aceh.
pub const DJPK_TO_BPS_REGIONS: &[((&str, &str), &str)] = &[
    (("01", "00"), "11"),
    (("01", "01"), "1107"),
    (("01", "02"), "1108"),
    (("01", "03"), "1103"),
    (("01", "04"), "1102"),
    (("01", "05"), "1106"),
    (("01", "06"), "1104"),
    (("01", "07"), "1105"),
    (("01", "08"), "1111"),
    (("01", "09"), "1110"),
    (("01", "10"), "1109"),
    (("01", "11"), "1101"),
    (("01", "12"), "1171"),
    (("01", "13"), "1172"),
    (("01", "14"), "1173"),
    (("01", "15"), "1174"),
    (("01", "16"), "1113"),
    (("01", "17"), "1112"),
    (("01", "18"), "1116"),
    (("01", "19"), "1115"),
    (("01", "20"), "1114"),
    (("01", "21"), "1117"),
    (("01", "22"), "1118"),
    (("01", "23"), "1175"),
];

pub fn bps_to_djpk(bps_code: &str) -> Option<(&'static str, &'static str)> {
    DJPK_TO_BPS_REGIONS
        .iter()
        .find(|(_, code)| *code == bps_code)
        .map(|(pair, _)| *pair)
}

/// BPS code of a DJPK region, known for Aceh only: DJPK numbers the other provinces in its own order too, and
/// guessing their BPS codes would attach a budget to the wrong region.
pub fn djpk_to_bps(provinsi: &str, pemda: &str) -> Option<&'static str> {
    DJPK_TO_BPS_REGIONS.iter().find(|(pair, _)| *pair == (provinsi, pemda)).map(|(_, code)| *code)
}

pub const INDONESIAN_MONTHS: &[(&str, u32)] = &[
    ("januari", 1),
    ("jan", 1),
    ("februari", 2),
    ("feb", 2),
    ("maret", 3),
    ("mar", 3),
    ("april", 4),
    ("apr", 4),
    ("mei", 5),
    ("juni", 6),
    ("jun", 6),
    ("juli", 7),
    ("jul", 7),
    ("agustus", 8),
    ("agu", 8),
    ("agt", 8),
    ("september", 9),
    ("sep", 9),
    ("oktober", 10),
    ("okt", 10),
    ("november", 11),
    ("nov", 11),
    ("desember", 12),
    ("des", 12),
];

pub fn parse_indonesian_month(raw: &str) -> Option<u32> {
    let norm = normalize_alias(raw);
    INDONESIAN_MONTHS
        .iter()
        .find(|(name, _)| *name == norm)
        .map(|(_, m)| *m)
}

fn strip_region_prefix(norm: &str) -> &str {
    for prefix in ["provinsi ", "prov ", "kabupaten ", "kab ", "kota "] {
        if let Some(rest) = norm.strip_prefix(prefix) {
            return rest.trim();
        }
    }
    norm
}

/// Resolve a BPS region label (incl. national `"indonesia"` -> `"0000"`) into canonical code.
pub fn bps_region_code(raw_label: &str) -> Option<&'static str> {
    let cleaned = normalize_alias(&raw_label.replace('.', " "));
    if cleaned == "indonesia" {
        return Some("0000");
    }
    match_aceh_bps_region(raw_label, None).map(|(code, _)| code)
}

/// Strict whitelist matching Provinsi Aceh + 18 Kabupaten + 5 Kota + alias Meulaboh.
pub fn match_aceh_bps_region(
    raw_label: &str,
    wilayah_code: Option<&str>,
) -> Option<(&'static str, &'static str)> {
    if let Some(code_raw) = wilayah_code {
        let digits: String = code_raw.chars().filter(|c| c.is_ascii_digit()).collect();
        if digits.len() >= 4
            && let Some(reg) = regency_by_code(&digits[..4])
        {
            return Some((reg.code, reg.name));
        }
        if matches!(digits.as_str(), "11" | "1100" | "1100000") {
            return Some((BPS_ACEH_PROVINCE_CODE, "Provinsi Aceh"));
        }
    }

    let cleaned = normalize_alias(raw_label);
    let nodot = normalize_alias(&cleaned.replace('.', " "));
    for candidate in [cleaned.as_str(), nodot.as_str(), strip_region_prefix(&nodot)] {
        if matches!(candidate, "aceh" | "provinsi aceh" | "prov aceh") {
            return Some((BPS_ACEH_PROVINCE_CODE, "Provinsi Aceh"));
        }
        if candidate == "meulaboh"
            && let Some(reg) = regency_by_code("1107")
        {
            return Some((reg.code, reg.name));
        }
        for reg in REGENCIES {
            let reg_norm = normalize_alias(&reg.name.replace('.', " "));
            let reg_bare = strip_region_prefix(&reg_norm);
            if candidate == reg_norm || candidate == reg_bare {
                return Some((reg.code, reg.name));
            }
        }
    }
    None
}

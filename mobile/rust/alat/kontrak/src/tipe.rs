//! Tipe permintaan dan balasan dari `components.schemas`.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};
use typify::{TypeSpace, TypeSpaceSettings};

use crate::Hasil;

/// Pembungkus `{data, meta}` dibuka SDK di satu tempat, jadi tidak menjadi tipe. Yang isinya bukan DTO bernama itu (dua
/// DTO server bisa bernama sama) tetap menjadi tipe, berisi `data`-nya saja.
const PEMBUNGKUS: [&str; 2] = ["Data_", "Halaman_"];

fn nama_rujukan(rujukan: &str) -> &str {
    rujukan.rsplit('/').next().unwrap_or(rujukan)
}

fn rujukan(v: &Value, hasil: &mut BTreeSet<String>) {
    match v {
        Value::Object(o) => {
            if let Some(Value::String(r)) = o.get("$ref") {
                hasil.insert(nama_rujukan(r).to_owned());
            }
            o.values().for_each(|v| rujukan(v, hasil));
        }
        Value::Array(a) => a.iter().for_each(|v| rujukan(v, hasil)),
        _ => {}
    }
}

/// Skema yang bisa muncul di balasan.
fn di_balasan(kontrak: &Value, skema: &Map<String, Value>) -> BTreeSet<String> {
    let mut antre = BTreeSet::new();
    for item in kontrak["paths"].as_object().into_iter().flat_map(Map::values) {
        for operasi in item.as_object().into_iter().flat_map(Map::values) {
            rujukan(&operasi["responses"], &mut antre);
        }
    }
    let mut hasil = BTreeSet::new();
    while let Some(nama) = antre.pop_first() {
        if hasil.insert(nama.clone()) {
            let mut lanjut = BTreeSet::new();
            rujukan(skema.get(&nama).unwrap_or(&Value::Null), &mut lanjut);
            antre.extend(lanjut.difference(&hasil).cloned());
        }
    }
    hasil
}

fn pindahkan_rujukan(v: &mut Value) {
    match v {
        Value::Object(o) => {
            if let Some(Value::String(r)) = o.get_mut("$ref") {
                *r = r.replace("#/components/schemas/", "#/definitions/");
            }
            o.values_mut().for_each(pindahkan_rujukan);
        }
        Value::Array(a) => a.iter_mut().for_each(pindahkan_rujukan),
        _ => {}
    }
}

fn skema(kontrak: &Value) -> Hasil<Map<String, Value>> {
    let semua = kontrak["components"]["schemas"]
        .as_object()
        .ok_or("components.schemas tidak ada")?;
    let balasan = di_balasan(kontrak, semua);
    let mut hasil = Map::new();
    for (nama, isi) in semua {
        let mut isi = isi.clone();
        if let Some(dalam) = PEMBUNGKUS.iter().find_map(|p| nama.strip_prefix(p)) {
            let data = &isi["properties"]["data"];
            let data = data.get("items").unwrap_or(data).clone();
            if semua.get(dalam.strip_prefix("Vec_").unwrap_or(dalam)) == Some(&data) {
                continue;
            }
            isi = data;
        }
        // Nilai baru dari server tidak boleh membuat seluruh balasan gagal dibaca.
        if balasan.contains(nama)
            && let Some(o) = isi.as_object_mut()
        {
            o.remove("enum");
        }
        pindahkan_rujukan(&mut isi);
        hasil.insert(nama.clone(), isi);
    }
    Ok(hasil)
}

pub fn hasilkan(kontrak: &Value) -> Hasil<String> {
    let akar =
        serde_json::from_value(json!({ "definitions": skema(kontrak)? })).map_err(|e| e.to_string())?;
    let mut ruang = TypeSpace::new(&TypeSpaceSettings::default());
    ruang.add_root_schema(akar).map_err(|e| e.to_string())?;
    let berkas = syn::parse2(ruang.to_stream().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    // Tanpa Debug, isi permintaan dan balasan tidak bisa tercetak ke log walau tidak sengaja.
    let hasil = prettyplease::unparse(&berkas)
        .replace("Clone, Debug,", "Clone,")
        .replace("\n    Debug,", "");
    if hasil.contains(" Debug,") {
        return Err("typify menulis derive Debug dengan bentuk baru".into());
    }
    Ok(hasil)
}

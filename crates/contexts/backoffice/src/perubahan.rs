//! What changed between the two states kept with an audit row, and masking of phone numbers in them.

use std::collections::BTreeMap;

use kernel::mask_phone;
use serde::Serialize;
use serde_json::Value;

const ENTITAS_PENGGUNA: &str = "pengguna";
const KUNCI_TELEPON: &str = "telepon";

/// One changed field: added (`DITAMBAH`), changed (`DIUBAH`) or removed (`DIHAPUS`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Perubahan {
    /// Dotted path of the field, `$` for a state that is not an object.
    pub path: String,
    pub jenis: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sebelum: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sesudah: Option<Value>,
}

/// Fields that differ, ordered by path. Arrays are compared as a whole.
pub fn perubahan(sebelum: Option<&Value>, sesudah: Option<&Value>) -> Vec<Perubahan> {
    let (mut lama, baru) = (ratakan(sebelum), ratakan(sesudah));
    let mut out: Vec<Perubahan> = Vec::new();
    for (path, nilai) in baru {
        match lama.remove(&path) {
            Some(b) if b == nilai => {}
            Some(b) => out.push(Perubahan { path, jenis: "DIUBAH", sebelum: Some(b), sesudah: Some(nilai) }),
            None => out.push(Perubahan { path, jenis: "DITAMBAH", sebelum: None, sesudah: Some(nilai) }),
        }
    }
    out.extend(lama.into_iter().map(|(path, b)| Perubahan { path, jenis: "DIHAPUS", sebelum: Some(b), sesudah: None }));
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

fn ratakan(keadaan: Option<&Value>) -> BTreeMap<String, Value> {
    fn telusuri(out: &mut BTreeMap<String, Value>, path: &str, nilai: &Value) {
        match nilai {
            Value::Object(isi) if !isi.is_empty() => {
                for (kunci, anak) in isi {
                    let anak_path = if path.is_empty() { kunci.clone() } else { format!("{path}.{kunci}") };
                    telusuri(out, &anak_path, anak);
                }
            }
            _ => {
                out.insert(if path.is_empty() { "$".into() } else { path.into() }, nilai.clone());
            }
        }
    }
    let mut out = BTreeMap::new();
    if let Some(v) = keadaan {
        telusuri(&mut out, "", v);
    }
    out
}

/// Masks phone numbers in a state or metadata of an audit row about a user; other rows stay as they are.
pub fn samarkan(entitas: &str, nilai: &mut Value) {
    if entitas != ENTITAS_PENGGUNA {
        return;
    }
    match nilai {
        Value::Object(isi) => {
            for (kunci, anak) in isi {
                match anak {
                    Value::String(teks) if kunci == KUNCI_TELEPON => *teks = mask_phone(teks),
                    _ => samarkan(entitas, anak),
                }
            }
        }
        Value::Array(isi) => isi.iter_mut().for_each(|anak| samarkan(entitas, anak)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn nested_fields_are_compared_by_path() {
        let lama = json!({ "nama": "A", "alamat": { "kota": "Sabang", "rt": 1 }, "hapus": null });
        let baru = json!({ "nama": "A", "alamat": { "kota": "Langsa", "rt": 1 }, "tag": ["x"] });
        let hasil = serde_json::to_value(perubahan(Some(&lama), Some(&baru))).unwrap();
        assert_eq!(
            hasil,
            json!([
                { "path": "alamat.kota", "jenis": "DIUBAH", "sebelum": "Sabang", "sesudah": "Langsa" },
                { "path": "hapus", "jenis": "DIHAPUS", "sebelum": null },
                { "path": "tag", "jenis": "DITAMBAH", "sesudah": ["x"] },
            ])
        );
        assert_eq!(perubahan(None, Some(&json!(3)))[0].path, "$");
        assert!(perubahan(None, None).is_empty());
    }

    #[test]
    fn only_phone_numbers_of_users_are_masked() {
        let mut v = json!({ "telepon": "+6281234567890", "lama": [{ "telepon": "+6281234567890" }], "nama": "Budi" });
        samarkan("pasar", &mut v);
        assert_eq!(v["telepon"], "+6281234567890");
        samarkan("pengguna", &mut v);
        assert_eq!(v, json!({ "telepon": "+62********890", "lama": [{ "telepon": "+62********890" }], "nama": "Budi" }));
    }
}

//! Request and response types from `components.schemas`.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};
use typify::{TypeSpace, TypeSpaceSettings};

use crate::CodegenResult;

/// The SDK opens `{data, meta}` in one place, so envelopes are not types. One whose content is not the DTO it is named after
/// (two server DTOs can share a name) stays a type that holds only its `data`.
const ENVELOPE_PREFIXES: [&str; 2] = ["Data_", "Halaman_"];

fn reference_name(reference: &str) -> &str {
    reference.rsplit('/').next().unwrap_or(reference)
}

fn collect_references(value: &Value, found: &mut BTreeSet<String>) {
    match value {
        Value::Object(object) => {
            if let Some(Value::String(r)) = object.get("$ref") {
                found.insert(reference_name(r).to_owned());
            }
            object.values().for_each(|value| collect_references(value, found));
        }
        Value::Array(items) => items.iter().for_each(|value| collect_references(value, found)),
        _ => {}
    }
}

/// Schemas that can appear in a response.
fn response_schemas(contract: &Value, schemas: &Map<String, Value>) -> BTreeSet<String> {
    let mut pending = BTreeSet::new();
    for item in contract["paths"].as_object().into_iter().flat_map(Map::values) {
        for operation in item.as_object().into_iter().flat_map(Map::values) {
            collect_references(&operation["responses"], &mut pending);
        }
    }
    let mut result = BTreeSet::new();
    while let Some(name) = pending.pop_first() {
        if result.insert(name.clone()) {
            let mut nested = BTreeSet::new();
            collect_references(schemas.get(&name).unwrap_or(&Value::Null), &mut nested);
            pending.extend(nested.difference(&result).cloned());
        }
    }
    result
}

fn rewrite_references(value: &mut Value) {
    match value {
        Value::Object(object) => {
            if let Some(Value::String(r)) = object.get_mut("$ref") {
                *r = r.replace("#/components/schemas/", "#/definitions/");
            }
            object.values_mut().for_each(rewrite_references);
        }
        Value::Array(items) => items.iter_mut().for_each(rewrite_references),
        _ => {}
    }
}

fn schemas(contract: &Value) -> CodegenResult<Map<String, Value>> {
    let all = contract["components"]["schemas"]
        .as_object()
        .ok_or("components.schemas is missing")?;
    let in_responses = response_schemas(contract, all);
    let mut result = Map::new();
    for (name, body) in all {
        let mut body = body.clone();
        if let Some(inner) = ENVELOPE_PREFIXES.iter().find_map(|p| name.strip_prefix(p)) {
            let data = &body["properties"]["data"];
            let data = data.get("items").unwrap_or(data).clone();
            if all.get(inner.strip_prefix("Vec_").unwrap_or(inner)) == Some(&data) {
                continue;
            }
            body = data;
        }
        // A new value from the server must not make the whole response unreadable.
        if in_responses.contains(name)
            && let Some(object) = body.as_object_mut()
        {
            object.remove("enum");
        }
        rewrite_references(&mut body);
        result.insert(name.clone(), body);
    }
    Ok(result)
}

pub fn generate(contract: &Value) -> CodegenResult<String> {
    let root =
        serde_json::from_value(json!({ "definitions": schemas(contract)? })).map_err(|e| e.to_string())?;
    let mut type_space = TypeSpace::new(&TypeSpaceSettings::default());
    type_space.add_root_schema(root).map_err(|e| e.to_string())?;
    let file = syn::parse2(type_space.to_stream().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    // Without Debug, a request or response body cannot reach the log by accident.
    let result = prettyplease::unparse(&file)
        .replace("Clone, Debug,", "Clone,")
        .replace("\n    Debug,", "");
    if result.contains(" Debug,") {
        return Err("typify writes the Debug derive in a new form".into());
    }
    Ok(result)
}

//! Maps `x-kode-galat` to recovery actions.

use std::collections::BTreeSet;
use std::fmt::Write;

use serde_json::Value;

use crate::CodegenResult;

/// The English name of each screen in the contract. An unknown one fails the generation, so it cannot be overlooked.
fn variant_name(screen: &str) -> CodegenResult<&'static str> {
    Ok(match screen {
        "aktifkan-2fa" => "EnableTwoFactor",
        "ganti-sandi" => "ChangePassword",
        "kode-etik" => "CodeOfConduct",
        "masuk" => "SignIn",
        "perbarui-aplikasi" => "UpdateApp",
        "selesaikan-konflik" => "ResolveConflict",
        other => return Err(format!("screen {other} is unknown to the SDK")),
    })
}

pub fn generate(contract: &Value) -> CodegenResult<String> {
    let entries = contract["components"]["x-kode-galat"]
        .as_array()
        .ok_or("x-kode-galat is missing")?;
    let mut screens = BTreeSet::new();
    let mut rows = String::new();
    let mut seen_codes = BTreeSet::new();
    for entry in entries {
        let text = |k: &str| {
            entry[k]
                .as_str()
                .ok_or_else(|| format!("{k} is missing in {entry}"))
        };
        let code = text("code")?;
        if !seen_codes.insert(code) {
            return Err(format!("{code} is listed twice"));
        }
        let action = match text("aksi")? {
            "TAMPILKAN" => "RecoveryAction::ShowMessage".to_owned(),
            "ULANGI" => "RecoveryAction::Retry".to_owned(),
            "REFRESH" => "RecoveryAction::RefreshSession".to_owned(),
            "BUKA_LAYAR" => {
                let target = text("layar")?;
                screens.insert(target);
                format!("RecoveryAction::OpenScreen(AppScreen::{})", variant_name(target)?)
            }
            other => return Err(format!("action {other} of {code} is unknown to the SDK")),
        };
        let _ = writeln!(rows, "    ({code:?}, {action}, {:?}),", text("teks")?);
    }
    let mut result = String::from(
        "use crate::domain::error::RecoveryAction;\n\n/// Screens the contract asks for when an error happens.\n\
         #[derive(Debug, Clone, Copy, PartialEq, Eq)]\npub enum AppScreen {\n",
    );
    for screen in &screens {
        let _ = writeln!(result, "    {},", variant_name(screen)?);
    }
    result.push_str(
        "}\n\nimpl AppScreen {\n    pub fn contract_name(self) -> &'static str {\n        match self {\n",
    );
    for screen in &screens {
        let _ = writeln!(
            result,
            "            Self::{} => {screen:?},",
            variant_name(screen)?
        );
    }
    result.push_str("        }\n    }\n}\n\n/// Code, action and the text to show.\n");
    let _ = writeln!(
        result,
        "pub(crate) const ERROR_CODES: &[(&str, RecoveryAction, &str)] = &[\n{rows}];"
    );
    Ok(result)
}

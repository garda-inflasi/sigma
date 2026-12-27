use std::path::Path;

use garda_sdk::domain::error::{ErrorKind, SdkError};
use uuid::Uuid;

/// Random UUID per install, sent as `X-Device-Id`. Kept in the app folder and not in the vault, because Keychain items
/// survive an uninstall. Not a secret.
pub fn installation_id(folder: &Path) -> Result<Uuid, SdkError> {
    let path = folder.join("installation_id");
    if let Some(existing) = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| text.trim().parse().ok())
    {
        return Ok(existing);
    }
    let new_id = Uuid::new_v4();
    let written = std::fs::create_dir_all(folder).and_then(|()| std::fs::write(&path, new_id.to_string()));
    written.map(|()| new_id).map_err(|e| {
        let is_full = e.kind() == std::io::ErrorKind::StorageFull;
        SdkError::local(if is_full {
            ErrorKind::StorageFull
        } else {
            ErrorKind::Storage
        })
    })
}

#[cfg(test)]
mod tests {
    use super::super::tests::TempDir;
    use super::*;

    #[test]
    fn the_id_stays_the_same_until_the_folder_is_gone() {
        let (a, b) = (TempDir::new(), TempDir::new());
        let id = installation_id(&a.0.join("x")).unwrap();
        assert_eq!(installation_id(&a.0.join("x")).unwrap(), id);
        assert_ne!(installation_id(&b.0).unwrap(), id);
        std::fs::write(a.0.join("x/installation_id"), "broken").unwrap();
        assert_ne!(installation_id(&a.0.join("x")).unwrap(), id);
    }
}

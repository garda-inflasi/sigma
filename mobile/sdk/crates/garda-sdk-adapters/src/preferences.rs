use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use garda_sdk::application::ports::Preferences;
use garda_sdk::domain::error::{ErrorKind, SdkError};

/// One JSON file in the private app folder.
#[derive(Debug)]
pub struct FilePreferences {
    path: PathBuf,
    lock: Mutex<()>,
}

impl FilePreferences {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            path: folder.join("preferences.json"),
            lock: Mutex::new(()),
        }
    }

    fn load(&self) -> BTreeMap<String, String> {
        std::fs::read(&self.path)
            .ok()
            .and_then(|json| serde_json::from_slice(&json).ok())
            .unwrap_or_default()
    }
}

impl Preferences for FilePreferences {
    fn read(&self, key: &str) -> Option<String> {
        let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        self.load().remove(key)
    }

    fn write(&self, key: &str, value: Option<&str>) -> Result<(), SdkError> {
        let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        let mut all = self.load();
        match value {
            Some(value) => all.insert(key.into(), value.into()),
            None => all.remove(key),
        };
        let json = serde_json::to_vec(&all).map_err(|_| SdkError::local(ErrorKind::Storage))?;
        // Renaming is atomic, so a crash leaves either the old or the new file.
        let new_file = self.path.with_extension("tmp");
        let folder = self.path.parent().map_or(Ok(()), std::fs::create_dir_all);
        folder
            .and_then(|()| std::fs::write(&new_file, json))
            .and_then(|()| std::fs::rename(&new_file, &self.path))
            .map_err(|e| crate::storage::file_error(&e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::tests::TempDir;

    #[test]
    fn values_survive_a_restart_and_a_broken_file_counts_as_empty() {
        let dir = TempDir::new();
        let folder = dir.0.join("not/yet");
        let preferences = FilePreferences::new(folder.clone());
        preferences.write("a", Some("1")).unwrap();
        preferences.write("b", Some("2")).unwrap();
        preferences.write("a", None).unwrap();
        let reopened = FilePreferences::new(folder.clone());
        assert_eq!(
            (reopened.read("a"), reopened.read("b").as_deref()),
            (None, Some("2"))
        );
        std::fs::write(folder.join("preferences.json"), "{").unwrap();
        assert_eq!(reopened.read("b"), None);
        reopened.write("c", Some("3")).unwrap();
        assert_eq!(reopened.read("c").as_deref(), Some("3"));
    }
}

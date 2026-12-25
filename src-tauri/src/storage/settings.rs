//! `settings.json`: preferences that belong to the user, not to a folder.

use super::json::{self, Parsed};
use super::Storage;
use crate::models::AppSettings;
use std::sync::atomic::Ordering;

pub(super) const SETTINGS_FILE: &str = "settings.json";

impl Storage {
    /// Never fails: the app has to start. Whatever went wrong is a notice, and
    /// the file that could not be used is still there.
    pub fn load_settings(&self) -> AppSettings {
        let path = self.data_dir.join(SETTINGS_FILE);
        let bytes = match json::read_bytes(&path) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => return AppSettings::default(),
            Err(key) => {
                // Saving these defaults later would replace the real ones.
                self.settings_out_of_reach.store(true, Ordering::Relaxed);
                eprintln!("[QMO] settings.json: {key}");
                self.notices.add("storage.settingsUnreadable", &[]);
                return AppSettings::default();
            }
        };
        match json::parse(&bytes) {
            Parsed::Ready(settings) => settings,
            Parsed::Newer => {
                self.notices.add("storage.settingsNewer", &[]);
                serde_json::from_slice(&bytes).unwrap_or_default()
            }
            // `AppSettings` defaults field by field, so reaching here means the
            // JSON itself is broken.
            Parsed::Corrupt => {
                match json::set_aside(&path) {
                    Ok(_) => self.notices.add("storage.settingsCorrupt", &[]),
                    Err(_) => {
                        self.settings_out_of_reach.store(true, Ordering::Relaxed);
                        self.notices.add("storage.settingsUnreadable", &[]);
                    }
                }
                AppSettings::default()
            }
        }
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<(), String> {
        if self.settings_out_of_reach.load(Ordering::Relaxed) {
            return Err(super::UNREADABLE.into());
        }
        json::write_versioned(&self.data_dir.join(SETTINGS_FILE), settings).map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::LayoutMode;
    use std::fs;
    use std::path::Path;

    fn load(dir: &Path) -> (AppSettings, Vec<String>) {
        let storage = Storage::new(dir.to_path_buf());
        let settings = storage.load_settings();
        let notices = storage.notices.take().into_iter().map(|n| n.key).collect();
        (settings, notices)
    }

    /// The exact regression behind "the welcome screen came back": one field
    /// this build cannot read must cost that field, not the whole file.
    #[test]
    fn an_unreadable_field_does_not_reset_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join(SETTINGS_FILE),
            r#"{
                "locale": "es",
                "first_run_completed": true,
                "favorite_folders": ["D:/camera"],
                "layout_mode": "a mode from a newer build",
                "last_batch_settings": { "video": "not an object at all" }
            }"#,
        )
        .unwrap();

        let (settings, notices) = load(dir.path());

        assert!(
            settings.first_run_completed,
            "the welcome screen would return"
        );
        assert_eq!(settings.locale, "es");
        assert_eq!(settings.favorite_folders, vec!["D:/camera".to_string()]);
        // Only the values that could not be read fall back.
        assert_eq!(settings.layout_mode, LayoutMode::default());
        assert!(settings.show_shortcuts, "older versions always had the bar");
        assert!(settings.last_batch_settings.is_none());
        // Nothing was thrown away behind the user's back.
        assert!(!dir.path().join("settings.json.corrupt").exists());
        assert!(notices.is_empty());
    }

    #[test]
    fn a_file_that_is_not_json_is_kept_and_the_user_is_told() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(SETTINGS_FILE), "{ truncated mid-writ").unwrap();

        let (settings, notices) = load(dir.path());

        assert!(!settings.first_run_completed);
        assert!(dir.path().join("settings.json.corrupt").exists());
        assert_eq!(notices, ["storage.settingsCorrupt"]);
    }

    #[test]
    fn missing_settings_are_simply_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let (settings, notices) = load(dir.path());
        assert!(!settings.first_run_completed);
        assert!(notices.is_empty());
    }

    #[test]
    fn settings_from_a_newer_version_are_used_but_never_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE);
        let newer = r#"{"schema_version": 7, "locale": "es", "invented_later": true}"#;
        fs::write(&path, newer).unwrap();
        let storage = Storage::new(dir.path().to_path_buf());

        let settings = storage.load_settings();
        assert_eq!(settings.locale, "es");
        assert!(storage.save_settings(&settings).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), newer);
    }

    /// A locked or unreadable file is not a missing one.
    #[test]
    fn settings_that_could_not_be_read_are_not_replaced_with_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE);
        fs::create_dir(&path).unwrap();
        let storage = Storage::new(dir.path().to_path_buf());
        let settings = storage.load_settings();
        fs::remove_dir(&path).unwrap();
        fs::write(&path, r#"{"locale": "es"}"#).unwrap();

        assert!(storage.save_settings(&settings).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), r#"{"locale": "es"}"#);
    }

    #[test]
    fn saving_leaves_no_temporary_file_behind() {
        let dir = tempfile::tempdir().unwrap();
        let settings = AppSettings {
            first_run_completed: true,
            ..AppSettings::default()
        };
        Storage::new(dir.path().to_path_buf())
            .save_settings(&settings)
            .unwrap();

        assert!(load(dir.path()).0.first_run_completed);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}

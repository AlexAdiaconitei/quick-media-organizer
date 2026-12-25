//! One running copy of the app per data folder.
//!
//! Two of them would save over each other's history. The lock is on the
//! folder, not on the app: copies with another `QMO_DATA_DIR` do not meet.
//! The system releases it when the process ends, however it ends.

use std::fs::{self, File, TryLockError};
use std::path::Path;
use std::time::{Duration, Instant};

const LOCK_FILE: &str = "app.lock";
/// After an update, the new copy starts while the old one is still leaving.
pub const RESTART_WAIT: Duration = Duration::from_secs(2);

/// Keep it for as long as the data is in use.
#[must_use]
pub struct InstanceLock(#[expect(dead_code, reason = "closing it releases the lock")] File);

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Another copy is using this folder.
    InUse,
    /// The disk cannot tell: some network folders have no locks.
    Unknown(String),
}

pub fn claim(data_dir: &Path, wait: Duration) -> Result<InstanceLock, Refusal> {
    let unknown = |error: std::io::Error| Refusal::Unknown(error.to_string());
    fs::create_dir_all(data_dir).map_err(unknown)?;
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(data_dir.join(LOCK_FILE))
        .map_err(unknown)?;
    let deadline = Instant::now() + wait;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(InstanceLock(file)),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(TryLockError::WouldBlock) => return Err(Refusal::InUse),
            Err(TryLockError::Error(error)) => return Err(unknown(error)),
        }
    }
}

/// There is no window yet, so this cannot use the table in `src/lib/i18n`.
#[cfg(desktop)]
pub fn tell_it_is_already_open(locale: Option<&str>) {
    let text = match locale {
        Some("es") => {
            "La app ya está abierta con estos mismos datos. Usa la ventana que ya tienes abierta."
        }
        _ => "The app is already open with this same data. Use the window you already have open.",
    };
    rfd::MessageDialog::new()
        .set_title("Quick Media Organizer")
        .set_description(text)
        .set_level(rfd::MessageLevel::Info)
        .show();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_data_folder_has_one_copy_of_the_app_at_a_time() {
        let dir = tempfile::tempdir().unwrap();
        let (data, other) = (dir.path().join("data"), dir.path().join("other"));
        let first = claim(&data, Duration::ZERO).ok().unwrap();
        assert_eq!(claim(&data, Duration::ZERO).err(), Some(Refusal::InUse));
        assert!(claim(&other, Duration::ZERO).is_ok());
        drop(first);
        assert!(claim(&data, Duration::ZERO).is_ok());
    }

    #[test]
    fn a_copy_that_is_restarting_waits_for_the_old_one_to_leave() {
        let dir = tempfile::tempdir().unwrap();
        let first = claim(dir.path(), Duration::ZERO).ok().unwrap();
        let leaving = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            drop(first);
        });
        assert!(claim(dir.path(), Duration::from_secs(10)).is_ok());
        leaving.join().unwrap();
    }
}

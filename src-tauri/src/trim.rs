//! Trims the current video in place, keeping a backup that undo can restore.
//!
//! Copying and cutting a large file takes a while, so the app state is only
//! locked at both ends: to learn which video to trim and, once the result is
//! ready, to swap the files and record the undo entry. Anything may happen to
//! the video in between, which is why it is checked again before the swap.

use crate::fs_util::{apply_timestamps, read_timestamps};
use crate::models::ActionResult;
use crate::path_util::TRIM_TEMP_PREFIX;
use crate::state::AppState;
use crate::video::{trim_backup_path, FfmpegTools};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

/// Shorter pieces than this are indistinguishable from a slip of the marker.
const MIN_SECONDS: f64 = 0.05;

/// The part of ffmpeg a trim needs, replaceable under test.
trait Cutter {
    fn duration(&self, video: &Path) -> Result<f64, String>;
    fn cut(&self, video: &Path, output: &Path, start: f64, end: f64) -> Result<(), String>;
}

impl Cutter for FfmpegTools {
    fn duration(&self, video: &Path) -> Result<f64, String> {
        self.probe_duration(video)
    }

    fn cut(&self, video: &Path, output: &Path, start: f64, end: f64) -> Result<(), String> {
        self.trim_lossless(video, output, start, end)
    }
}

pub fn trim_current_video(
    state: &Mutex<AppState>,
    start: f64,
    end: f64,
) -> Result<ActionResult, String> {
    trim_with(state, start, end, FfmpegTools::locate)
}

fn trim_with<C: Cutter>(
    state: &Mutex<AppState>,
    start: f64,
    end: f64,
    cutter: impl FnOnce() -> Result<C, String>,
) -> Result<ActionResult, String> {
    // Two trims of one video would share the temporary file.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);

    let (folder, item) = {
        let mut guard = lock(state)?;
        let folder = guard.folder_path.clone().ok_or("No folder open")?;
        let item = guard
            .current_item()
            .cloned()
            .ok_or("No media item selected")?;
        if !item.is_video {
            return Ok(guard.fail("action.notAVideo"));
        }
        (folder, item)
    };
    let video = PathBuf::from(&item.paths[0]);

    let cutter = cutter()?;
    let original = Fingerprint::of(&video)?;
    let duration = cutter.duration(&video)?;
    let start = start.max(0.0);
    let end = end.min(duration);
    if end <= start + MIN_SECONDS {
        return Ok(lock(state)?.fail("action.trimTooShort"));
    }
    if start < MIN_SECONDS && (duration - end) < MIN_SECONDS {
        return Ok(lock(state)?.fail("action.trimNothing"));
    }

    let files = TrimFiles {
        backup: trim_backup_path(&folder, &video),
        trimmed: temporary_path(&video),
        video,
    };
    if let Err(error) = files.prepare(&cutter, start, end) {
        files.discard(&original);
        return Err(error);
    }

    let mut guard = lock(state)?;
    let still_there = guard.folder_path.as_ref() == Some(&folder)
        && guard.items.iter().any(|queued| queued.paths == item.paths)
        && original.matches(&files.video);
    if !still_there {
        files.discard(&original);
        return Ok(guard.fail("action.trimInterrupted"));
    }
    files.swap()?;
    Ok(guard.record_trim(&files.backup, &files.video, item.paths))
}

fn lock(state: &Mutex<AppState>) -> Result<std::sync::MutexGuard<'_, AppState>, String> {
    state.lock().map_err(|error| error.to_string())
}

/// Hidden name next to the video, so the swap is a rename.
fn temporary_path(video: &Path) -> PathBuf {
    let name = video
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("video.mp4");
    video.with_file_name(format!("{TRIM_TEMP_PREFIX}{name}"))
}

/// Enough to notice that a file was replaced while it was being read.
#[derive(PartialEq)]
struct Fingerprint {
    size: u64,
    modified: SystemTime,
}

impl Fingerprint {
    fn of(path: &Path) -> Result<Self, String> {
        let metadata = fs::metadata(path).map_err(|error| error.to_string())?;
        Ok(Self {
            size: metadata.len(),
            modified: metadata.modified().map_err(|error| error.to_string())?,
        })
    }

    fn matches(&self, path: &Path) -> bool {
        Self::of(path).is_ok_and(|current| current == *self)
    }
}

struct TrimFiles {
    video: PathBuf,
    backup: PathBuf,
    trimmed: PathBuf,
}

impl TrimFiles {
    fn prepare(&self, cutter: &impl Cutter, start: f64, end: f64) -> Result<(), String> {
        if let Some(parent) = self.backup.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        fs::copy(&self.video, &self.backup).map_err(|error| error.to_string())?;
        cutter.cut(&self.video, &self.trimmed, start, end)
    }

    /// Drops the work files. The backup goes too, but only while the original
    /// is intact where it was: otherwise it may be the last copy.
    fn discard(&self, original: &Fingerprint) {
        let _ = fs::remove_file(&self.trimmed);
        if original.matches(&self.video) {
            let _ = fs::remove_file(&self.backup);
        }
    }

    fn swap(&self) -> Result<(), String> {
        let timestamps = read_timestamps(&self.video).map_err(|error| error.to_string())?;
        if let Err(error) = fs::remove_file(&self.video) {
            let _ = fs::remove_file(&self.trimmed);
            let _ = fs::remove_file(&self.backup);
            return Err(error.to_string());
        }
        if let Err(error) = fs::rename(&self.trimmed, &self.video) {
            let _ = fs::copy(&self.backup, &self.video);
            let _ = fs::remove_file(&self.trimmed);
            return Err(format!("Failed to replace video file: {error}"));
        }
        // Best effort: the trim already succeeded and the backup is on disk, so
        // failing here would leave a trimmed file with no way to undo it.
        let _ = apply_timestamps(&self.video, &timestamps);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Stands in for ffmpeg and lets a test act while the cut is running.
    struct FakeCutter<F>(F);

    impl<F: Fn()> Cutter for FakeCutter<F> {
        fn duration(&self, _video: &Path) -> Result<f64, String> {
            (self.0)();
            Ok(10.0)
        }

        fn cut(&self, _video: &Path, output: &Path, _start: f64, _end: f64) -> Result<(), String> {
            (self.0)();
            fs::write(output, b"trimmed").map_err(|error| error.to_string())
        }
    }

    fn open_album(dir: &Path) -> (Mutex<AppState>, PathBuf) {
        let album = dir.join("album");
        fs::create_dir_all(&album).unwrap();
        let video = album.join("clip.mp4");
        fs::write(&video, b"the original video").unwrap();
        let mut state = AppState::new(dir.join("data"));
        state.open_folder(album).unwrap();
        (Mutex::new(state), video)
    }

    fn work_files(video: &Path) -> usize {
        let backups = video
            .with_file_name(crate::path_util::APP_FOLDER_NAME)
            .join("trim-backups");
        let backups = fs::read_dir(backups).map_or(0, |entries| entries.count());
        backups + usize::from(temporary_path(video).exists())
    }

    #[test]
    fn the_app_state_is_free_while_ffmpeg_works() {
        let dir = tempfile::tempdir().unwrap();
        let (state, video) = open_album(dir.path());

        let result = trim_with(&state, 1.0, 5.0, || {
            assert!(state.try_lock().is_ok(), "locked while looking for ffmpeg");
            Ok(FakeCutter(|| {
                assert!(state.try_lock().is_ok(), "locked while ffmpeg runs");
            }))
        })
        .unwrap();

        assert!(result.success, "{}", result.message_key);
        assert_eq!(fs::read(&video).unwrap(), b"trimmed");
        state.lock().unwrap().undo_last().unwrap();
        assert_eq!(fs::read(&video).unwrap(), b"the original video");
    }

    #[test]
    fn a_video_that_changed_meanwhile_is_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let (state, video) = open_album(dir.path());

        let result = trim_with(&state, 1.0, 5.0, || {
            Ok(FakeCutter(|| {
                fs::write(&video, b"someone else's newer version").unwrap()
            }))
        })
        .unwrap();

        assert_eq!(result.message_key, "action.trimInterrupted");
        assert_eq!(fs::read(&video).unwrap(), b"someone else's newer version");
        assert!(!temporary_path(&video).exists());
    }

    #[test]
    fn a_video_deleted_meanwhile_stays_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let (state, video) = open_album(dir.path());

        let result = trim_with(&state, 1.0, 5.0, || {
            Ok(FakeCutter(|| {
                let mut guard = state.lock().unwrap();
                if guard.current_item().is_some() && work_files(&video) > 0 {
                    guard.trash_current().unwrap();
                }
            }))
        })
        .unwrap();

        assert_eq!(result.message_key, "action.trimInterrupted");
        assert!(!video.exists());
        let trashed = video.with_file_name("_deleted").join("clip.mp4");
        assert_eq!(fs::read(trashed).unwrap(), b"the original video");
    }

    #[test]
    fn a_failed_cut_leaves_only_the_original() {
        struct Broken;
        impl Cutter for Broken {
            fn duration(&self, _video: &Path) -> Result<f64, String> {
                Ok(10.0)
            }
            fn cut(&self, _: &Path, output: &Path, _: f64, _: f64) -> Result<(), String> {
                fs::write(output, b"half").unwrap();
                Err("ffmpeg trim failed".into())
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let (state, video) = open_album(dir.path());

        assert!(trim_with(&state, 1.0, 5.0, || Ok(Broken)).is_err());

        assert_eq!(fs::read(&video).unwrap(), b"the original video");
        assert_eq!(work_files(&video), 0);
    }
}

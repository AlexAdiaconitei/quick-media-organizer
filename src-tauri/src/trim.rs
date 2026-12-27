//! Trims the current video in place, keeping a backup that undo can restore.
//!
//! Cutting a large file takes a while, so the app state is only locked at both
//! ends: to learn which video to trim and, once the result is ready, to swap
//! the files and record the undo entry. Nothing else in the app can touch the
//! video in between. Other programs can, so it is checked again before the
//! swap.

use crate::backups;
use crate::cut::{
    self, CutContext, CutDestination, CutError, CutOutput, CutPrecision, CutRequest, KeepRange,
    PreparedCut,
};
use crate::models::ActionResult;
use crate::state::AppState;
use crate::video::FfmpegTools;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, PoisonError};

pub fn trim_current_video(
    state: &Mutex<AppState>,
    start: f64,
    end: f64,
) -> Result<ActionResult, String> {
    trim_with(state, start, end, |request, backup_dir| {
        let tools = FfmpegTools::locate().map_err(CutError::Failed)?;
        cut::prepare(
            request,
            &CutContext {
                tools: &tools,
                video_backends: &|| Ok(Vec::new()),
                backup_dir,
                temp_tag: "",
                cancel: &AtomicBool::new(false),
                on_progress: &|_| {},
            },
        )
    })
}

/// `prepare` is [`cut::prepare`], replaceable under test.
fn trim_with(
    state: &Mutex<AppState>,
    start: f64,
    end: f64,
    prepare: impl FnOnce(&CutRequest, &Path) -> Result<PreparedCut, CutError>,
) -> Result<ActionResult, String> {
    // Trimming one video twice at once would waste the second cut.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);

    let (folder, item, _claim) = {
        let mut guard = lock(state)?;
        let folder = guard.folder_path.clone().ok_or("No folder open")?;
        if let Err(key) = guard.settle_first() {
            return Ok(guard.fail(&key));
        }
        let item = guard
            .current_item()
            .cloned()
            .ok_or("No media item selected")?;
        if !item.is_video {
            return Ok(guard.fail("action.notAVideo"));
        }
        let claim = match guard.locks.claim(&[], &item.paths) {
            Ok(claim) => claim,
            Err(used) => return Ok(guard.in_use(&used)),
        };
        (folder, item, claim)
    };

    let request = CutRequest {
        source: item.paths[0].clone(),
        keep: vec![KeepRange {
            start_ms: milliseconds(start),
            end_ms: milliseconds(end),
            name: None,
        }],
        any_order: false,
        drop_audio: false,
        output: CutOutput::Joined,
        precision: CutPrecision::Keyframe,
        // The panel says that trimming replaces the file.
        destination: CutDestination::ReplaceOriginal { confirmed: true },
    };
    let backup_dir = backups::folder_in(&folder);
    let prepared = match prepare(&request, &backup_dir) {
        Ok(prepared) => prepared,
        Err(error) => return explain(state, error),
    };

    let mut guard = lock(state)?;
    let still_there = guard.folder_path.as_ref() == Some(&folder)
        && guard.items.iter().any(|queued| queued.paths == item.paths);
    if !still_there {
        return Ok(guard.fail("action.trimInterrupted"));
    }
    let report = match prepared.publish() {
        Ok(report) => report,
        Err(error) => {
            drop(guard);
            return explain(state, error);
        }
    };
    let early_ms = request.keep[0]
        .start_ms
        .saturating_sub(report.pieces[0].start_ms);
    guard.record_trim(&report, item.paths, early_ms)
}

/// Problems the user can act on become a message; the rest are errors.
fn explain(state: &Mutex<AppState>, error: CutError) -> Result<ActionResult, String> {
    let Some(key) = error.message_key() else {
        return Err(error.to_string());
    };
    eprintln!("[QMO] Trim refused: {error}");
    Ok(lock(state)?.fail(key))
}

fn milliseconds(seconds: f64) -> u64 {
    (seconds.max(0.0) * 1000.0).round() as u64
}

fn lock(state: &Mutex<AppState>) -> Result<std::sync::MutexGuard<'_, AppState>, String> {
    state.lock().map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cut::{TrimNote, TrimStage};
    use crate::path_util::APP_FOLDER_NAME;
    use crate::storage::json::faults::{inject, Fault};
    use std::fs;
    use std::path::PathBuf;

    fn open_album(dir: &Path) -> (Mutex<AppState>, PathBuf) {
        open_album_with(dir, "clip.mp4")
    }

    fn open_album_with(dir: &Path, name: &str) -> (Mutex<AppState>, PathBuf) {
        let album = dir.join("album");
        fs::create_dir_all(&album).unwrap();
        let video = album.join(name);
        fs::write(&video, b"the original video").unwrap();
        let mut state = AppState::new(dir.join("data"));
        state.open_folder(album).unwrap();
        (Mutex::new(state), video)
    }

    /// Everything in the album except the video and the session.
    fn leftovers(video: &Path) -> Vec<String> {
        walkdir::WalkDir::new(video.parent().unwrap())
            .into_iter()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_type().is_file() && entry.path() != video)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name != "session.json")
            .collect()
    }

    #[test]
    fn the_app_state_is_free_while_ffmpeg_works() {
        let dir = tempfile::tempdir().unwrap();
        let (state, video) = open_album(dir.path());

        let result = trim_with(&state, 1.0, 5.0, |request, backups| {
            assert!(state.try_lock().is_ok(), "locked while ffmpeg runs");
            assert_eq!(
                (request.keep[0].start_ms, request.keep[0].end_ms),
                (1000, 5000)
            );
            Ok(PreparedCut::replacing(&video, b"trimmed", "mp4", backups))
        })
        .unwrap();

        assert!(result.success, "{}", result.message_key);
        // The cut started at 0 and not at 1 s.
        assert_eq!(result.message_key, "action.trimmedEarlier");
        assert_eq!(result.message_args["seconds"], "1.0");
        assert_eq!(fs::read(&video).unwrap(), b"trimmed");
        state.lock().unwrap().undo_last().unwrap();
        assert_eq!(fs::read(&video).unwrap(), b"the original video");
        assert_eq!(leftovers(&video), Vec::<String>::new());
    }

    /// A camera stream comes back as MP4, so the file in the queue is another.
    #[test]
    fn a_trim_that_changes_the_container_can_be_undone() {
        let dir = tempfile::tempdir().unwrap();
        let (state, video) = open_album_with(dir.path(), "clip.mts");
        // Its name is taken, and that file is not ours to overwrite.
        let taken = video.with_extension("mp4");
        fs::write(&taken, b"another video").unwrap();

        let result = trim_with(&state, 1.0, 5.0, |_, backups| {
            Ok(PreparedCut::replacing(&video, b"trimmed", "mp4", backups))
        })
        .unwrap();

        let trimmed = video.with_file_name("clip (2).mp4");
        assert!(result.success);
        assert_eq!(
            result.state.item.unwrap().paths,
            [trimmed.to_string_lossy()]
        );
        assert_eq!(fs::read(&trimmed).unwrap(), b"trimmed");
        assert!(!video.exists());

        let undone = state.lock().unwrap().undo_last().unwrap();
        assert_eq!(undone.state.item.unwrap().paths, [video.to_string_lossy()]);
        assert_eq!(fs::read(&video).unwrap(), b"the original video");
        assert_eq!(fs::read(&taken).unwrap(), b"another video");
        assert!(!trimmed.exists());
    }

    fn trimmed_album(dir: &Path, name: &str) -> (Mutex<AppState>, PathBuf) {
        let (state, video) = open_album_with(dir, name);
        let result = trim_with(&state, 0.0, 5.0, |_, backups| {
            Ok(PreparedCut::replacing(&video, b"trimmed", "mp4", backups))
        })
        .unwrap();
        assert!(result.success);
        (state, video)
    }

    /// Edited in another program after trimming it here.
    #[test]
    fn undo_keeps_a_trimmed_video_that_was_changed_later() {
        let dir = tempfile::tempdir().unwrap();
        let (state, video) = trimmed_album(dir.path(), "clip.mp4");
        fs::write(&video, b"trimmed and then edited").unwrap();

        let undone = state.lock().unwrap().undo_last().unwrap();

        assert!(undone.success);
        assert_eq!(fs::read(&video).unwrap(), b"the original video");
        let kept = video.with_file_name("clip (2).mp4");
        assert_eq!(fs::read(kept).unwrap(), b"trimmed and then edited");
        assert_eq!(state.lock().unwrap().items.len(), 2);
    }

    /// Trimming a camera stream frees its name, and the same clip can be
    /// copied from the camera again.
    #[test]
    fn undo_keeps_a_new_file_that_took_the_name_of_the_original() {
        let dir = tempfile::tempdir().unwrap();
        let (state, video) = trimmed_album(dir.path(), "clip.mts");
        fs::write(&video, b"copied from the camera").unwrap();
        fs::write(video.with_extension("mp4"), b"another edit").unwrap();

        assert!(state.lock().unwrap().undo_last().unwrap().success);

        assert_eq!(fs::read(&video).unwrap(), b"the original video");
        let copied = video.with_file_name("clip (2).mts");
        assert_eq!(fs::read(copied).unwrap(), b"copied from the camera");
        let edited = video.with_extension("mp4");
        assert_eq!(fs::read(edited).unwrap(), b"another edit");
    }

    /// Sessions saved before trims remembered their result.
    #[test]
    fn an_old_undo_entry_still_works_and_deletes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let (state, video) = trimmed_album(dir.path(), "clip.mp4");
        let mut state = state.into_inner().unwrap();
        let mut entry = serde_json::to_value(&state.undo_stack[0]).unwrap();
        entry.as_object_mut().unwrap().remove("trimmed").unwrap();
        state.undo_stack[0] = serde_json::from_value(entry).unwrap();

        let undone = state.undo_last().unwrap();

        assert_eq!(undone.message_key, "action.undoneKept");
        assert_eq!(undone.message_args["name"], "clip (2).mp4");
        assert_eq!(fs::read(&video).unwrap(), b"the original video");
        let kept = video.with_file_name("clip (2).mp4");
        assert_eq!(fs::read(kept).unwrap(), b"trimmed");
    }

    #[test]
    fn the_note_stays_until_the_undo_entry_is_saved() {
        for can_save in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let (state, video) = open_album(dir.path());
            let app_folder = video.with_file_name(APP_FOLDER_NAME);
            let session = {
                let state = state.lock().unwrap();
                let id = state.workspace_id.clone().unwrap();
                let folder = dir.path().join("data/workspaces").join(id.as_str());
                folder.join("session.json")
            };
            let _fault = (!can_save).then(|| inject(&session, Fault::Fails));
            trim_with(&state, 0.0, 5.0, |_, backups| {
                Ok(PreparedCut::replacing(&video, b"trimmed", "mp4", backups))
            })
            .unwrap();

            let backups = app_folder.join("backups");
            let notes: Vec<PathBuf> = fs::read_dir(&backups)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .filter(|path| TrimNote::is_note(path))
                .collect();
            assert_eq!(notes.is_empty(), can_save, "{notes:?}");
            if let [note] = &notes[..] {
                let stage = TrimNote::read(note).unwrap().stage_on_disk(&backups);
                assert_eq!(stage, TrimStage::Replaced);
            }
        }
    }

    #[test]
    fn a_track_that_is_left_behind_is_mentioned() {
        let Ok(ffmpeg) = crate::video::find_binary("ffmpeg") else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let (state, video) = open_album_with(dir.path(), "clip.mov");
        let rendered = crate::video::no_window_command(&ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg("testsrc=size=320x180:rate=30:duration=6")
            .args(["-c:v", "libx264", "-g", "30", "-pix_fmt", "yuv420p"])
            .args(["-timecode", "01:00:00:00"])
            .arg(&video)
            .status()
            .unwrap();
        assert!(rendered.success());

        let result = trim_current_video(&state, 0.0, 3.0).unwrap();

        assert_eq!(result.message_key, "action.trimmed");
        assert_eq!(result.notes, ["action.trimTracksDropped"]);
    }

    #[cfg(windows)]
    #[test]
    fn a_video_open_in_another_program_is_refused_before_working() {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        if crate::video::find_binary("ffmpeg").is_err() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let (state, video) = open_album(dir.path());
        let _busy = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&video)
            .unwrap();

        let result = trim_current_video(&state, 1.0, 5.0).unwrap();

        assert_eq!(result.message_key, "action.trimInUse");
        assert_eq!(leftovers(&video), Vec::<String>::new());
        let app_folder = video.with_file_name(APP_FOLDER_NAME);
        assert!(!app_folder.join("backups").exists());
    }

    /// The window asks ffprobe about the new video as soon as it is trimmed.
    #[cfg(windows)]
    #[test]
    fn a_trim_is_undone_although_the_new_video_is_being_read() {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ_AND_WRITE: u32 = 3;
        let dir = tempfile::tempdir().unwrap();
        let (state, video) = open_album(dir.path());
        let original = fs::read(&video).unwrap();
        let trimmed = trim_with(&state, 1.0, 5.0, |_, backups| {
            Ok(PreparedCut::replacing(&video, b"trimmed", "mp4", backups))
        });
        assert!(trimmed.unwrap().success);

        let reader = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ_AND_WRITE)
            .open(&video)
            .unwrap();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(400));
                drop(reader);
            });
            assert!(state.lock().unwrap().undo_last().unwrap().success);
        });
        assert_eq!(fs::read(&video).unwrap(), original);
    }

    #[test]
    fn a_video_that_changed_meanwhile_is_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let (state, video) = open_album(dir.path());

        let result = trim_with(&state, 1.0, 5.0, |_, backups| {
            let prepared = PreparedCut::replacing(&video, b"trimmed", "mp4", backups);
            fs::write(&video, b"someone else's newer version").unwrap();
            Ok(prepared)
        })
        .unwrap();

        assert_eq!(result.message_key, "action.trimInterrupted");
        assert_eq!(fs::read(&video).unwrap(), b"someone else's newer version");
        assert_eq!(leftovers(&video), Vec::<String>::new());
    }

    #[test]
    fn a_video_cannot_be_deleted_while_it_is_trimmed() {
        let dir = tempfile::tempdir().unwrap();
        let (state, video) = open_album(dir.path());

        let result = trim_with(&state, 1.0, 5.0, |_, backups| {
            let prepared = PreparedCut::replacing(&video, b"trimmed", "mp4", backups);
            let refused = state.lock().unwrap().trash_current().unwrap();
            assert_eq!(refused.message_key, "action.fileInUse");
            Ok(prepared)
        })
        .unwrap();

        assert!(result.success);
        assert_eq!(fs::read(&video).unwrap(), b"trimmed");
        // It is free again.
        let mut state = state.lock().unwrap();
        assert!(state.trash_current().unwrap().success);
    }

    #[test]
    fn an_unreliable_cut_is_explained_and_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let (state, video) = open_album(dir.path());

        let result = trim_with(&state, 1.0, 5.0, |_, _| {
            Err(CutError::Unreliable("no".into()))
        })
        .unwrap();

        assert!(!result.success);
        assert_eq!(result.message_key, "action.trimUnreliable");
        assert_eq!(fs::read(&video).unwrap(), b"the original video");
        assert!(state.lock().unwrap().undo_last().is_err());
    }

    /// H13: with a keyframe every 10 s, cutting at 14 s used to leave six
    /// seconds of sound before the first picture.
    #[test]
    fn sound_and_picture_start_together_far_from_a_keyframe() {
        use crate::video::{find_binary, no_window_command};
        let Ok(ffmpeg) = find_binary("ffmpeg") else {
            eprintln!("skipping: ffmpeg not installed");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let (state, video) = open_album(dir.path());
        let rendered = no_window_command(&ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg("testsrc=size=320x180:rate=30:duration=30")
            .args(["-f", "lavfi", "-i", "sine=duration=30"])
            .args(["-c:v", "libx264", "-preset", "veryfast", "-bf", "3"])
            .args(["-g", "300", "-keyint_min", "300", "-sc_threshold", "0"])
            .args(["-pix_fmt", "yuv420p", "-c:a", "aac"])
            .arg(&video)
            .status()
            .unwrap();
        assert!(rendered.success());

        let result = trim_current_video(&state, 14.0, 25.0).unwrap();
        assert!(result.success, "{}", result.message_key);

        let start_of = |stream: &str| -> f64 {
            let output = no_window_command(&find_binary("ffprobe").unwrap())
                .args(["-v", "error", "-select_streams", stream])
                .args(["-show_entries", "stream=start_time", "-of", "csv=p=0"])
                .arg(&video)
                .output()
                .unwrap();
            String::from_utf8_lossy(&output.stdout)
                .trim()
                .parse()
                .unwrap()
        };
        let offset = (start_of("v:0") - start_of("a:0")).abs();
        assert!(offset < 0.1, "picture and sound start {offset:.3} s apart");
    }
}

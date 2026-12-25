//! Ways in which the app could lose a photo or a history, found by reviewing
//! it. Every one of them happened before.

use crate::batch::runner::new_job_status;
use crate::batch::{BatchJobStatus, BatchReplacement};
use crate::cut::Fingerprint;
use crate::models::PathPair;
use crate::state::AppState;
use crate::storage::json::faults::{inject, Fault};
use crate::storage::{self, Folder, WorkspaceId};
use crate::undo::{restore, InTheWay, RestoreError, Written};
use crate::workspaces::{relocate, Request};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const OLD_SESSION: &str = include_str!("storage/fixtures/v0.2.0/session.json");

/// Every file holds "<album>/<name>", so that none passes for another.
fn album(parent: &Path, name: &str, names: &[&str]) -> PathBuf {
    let album = parent.join(name);
    fs::create_dir_all(&album).unwrap();
    for file in names {
        fs::write(album.join(file), format!("{name}/{file}")).unwrap();
    }
    album
}

fn files(root: &Path) -> BTreeMap<String, String> {
    walkdir::WalkDir::new(root)
        .into_iter()
        .map(Result::unwrap)
        .filter(|entry| entry.file_type().is_file())
        .map(|entry| {
            let name = entry.path().strip_prefix(root).unwrap().to_string_lossy();
            let content = fs::read_to_string(entry.path()).unwrap();
            (name.replace('\\', "/"), content)
        })
        .collect()
}

fn open(data: &Path, album: &Path) -> AppState {
    let mut state = AppState::new(data.to_path_buf());
    state.open_folder(album.to_path_buf()).unwrap();
    state
}

fn session_file(data: &Path, id: &WorkspaceId) -> PathBuf {
    data.join("workspaces")
        .join(id.as_str())
        .join("session.json")
}

fn leave_old_session(album: &Path) -> PathBuf {
    let dir = album.join(".quick-media-organizer");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("session.json"), OLD_SESSION).unwrap();
    dir.join("session.json")
}

fn text(path: &Path) -> String {
    path.to_string_lossy().to_string()
}

fn notice_keys(state: &AppState) -> Vec<String> {
    let notices = state.storage.notices.take();
    notices.into_iter().map(|notice| notice.key).collect()
}

// --- Undo and files that are in the way -------------------------------------

/// Cameras repeat numbers: another `a.jpg` arrives after deleting the first.
#[test]
fn undo_never_replaces_a_file_that_is_in_the_way() {
    type Act = fn(&mut AppState);
    let actions: [Act; 3] = [
        |state| drop(state.trash_current().unwrap()),
        |state| drop(state.rename_current("beach").unwrap()),
        |state| {
            let folder = Some("trips".to_string());
            drop(state.move_current_to_folder(folder, None).unwrap());
        },
    ];
    for act in actions {
        let dir = tempfile::tempdir().unwrap();
        let album = album(dir.path(), "album", &["a.jpg", "b.jpg"]);
        let mut state = open(&dir.path().join("data"), &album);
        act(&mut state);
        fs::write(album.join("a.jpg"), "new photo").unwrap();
        let before = files(&album);

        let result = state.undo_last().unwrap();
        assert!(!result.success);
        assert_eq!(result.message_key, "action.undoBlocked");
        assert_eq!(result.message_args["name"], "a.jpg");
        assert_eq!(files(&album), before);

        // Once it is out of the way, the same undo works.
        fs::rename(album.join("a.jpg"), album.join("new.jpg")).unwrap();
        assert!(state.undo_last().unwrap().success);
        assert_eq!(files(&album)["a.jpg"], "album/a.jpg");
        assert_eq!(files(&album)["new.jpg"], "new photo");
    }
}

#[test]
fn an_undo_that_cannot_finish_moves_nothing_and_keeps_what_the_app_generated() {
    let dir = tempfile::tempdir().unwrap();
    let names = ["a.bak", "a.webp", "b.bak", "b.jpg", "b.webp"];
    let album = album(dir.path(), "album", &names);
    let before = files(&album);
    let pair = |from: &str, to: &str| PathPair {
        from: text(&album.join(from)),
        to: text(&album.join(to)),
    };
    let written = ["a.webp", "b.webp"].map(|name| Written {
        path: album.join(name),
        fingerprint: Fingerprint::of(&album.join(name)).ok(),
    });

    let taken = [pair("a.bak", "a.jpg"), pair("b.bak", "b.jpg")];
    let error = restore(&taken, InTheWay::Blocks).unwrap_err();
    assert_eq!(error, RestoreError::Taken(album.join("b.jpg")));
    assert_eq!(files(&album), before);

    // The last one fails when the rest is done.
    let too_long = "c".repeat(300);
    let moves = [pair("a.bak", "b.jpg"), pair("b.bak", &too_long)];
    let error = restore(&moves, InTheWay::MakesWay(&written)).unwrap_err();
    assert!(matches!(error, RestoreError::Failed(_)));
    assert_eq!(files(&album), before);

    let possible = [pair("a.bak", "a.webp")];
    let kept = restore(&possible, InTheWay::MakesWay(&written[..1])).unwrap();
    assert!(kept.is_empty());
    assert_eq!(files(&album)["a.webp"], "album/a.bak");
}

/// The user empties `_deleted`.
#[test]
fn an_undo_whose_files_are_gone_makes_room_for_the_older_ones() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let album = album(dir.path(), "album", &["a.jpg", "b.jpg", "c.jpg"]);
    let mut state = open(&data, &album);
    state.rename_current("beach").unwrap();
    state.trash_current().unwrap();
    fs::remove_dir_all(album.join("_deleted")).unwrap();

    // Another card in the reader, or none, proves nothing.
    let away = dir.path().join("away");
    fs::rename(&album, &away).unwrap();
    let result = state.undo_last().unwrap();
    assert_eq!(result.message_key, "action.undoMissing");
    assert_eq!(state.undo_stack.len(), 2);
    fs::rename(&away, &album).unwrap();

    let result = state.undo_last().unwrap();
    assert!(!result.success);
    assert_eq!(result.message_key, "action.undoGone");
    drop(state);
    let mut state = open(&data, &album);
    assert_eq!(state.undo_stack.len(), 1);
    assert!(state.undo_last().unwrap().success);
    assert!(album.join("a.jpg").exists());
}

/// Without the backup, what is in the place of the original is the result.
#[test]
fn a_converted_file_does_not_pass_for_the_original() {
    let dir = tempfile::tempdir().unwrap();
    let (album, mut replaced) = converted_album(dir.path());
    let mut state = open(&dir.path().join("data"), &album);
    let id = state.workspace_id.clone();
    for remembers in [true, false] {
        if !remembers {
            replaced[0].converted_file = None;
        }
        fs::write(album.join("a.bak"), "backup").unwrap();
        state.record_batch(&job(id.as_ref(), &replaced)).unwrap();
        fs::remove_file(album.join("a.bak")).unwrap();
        let result = state.undo_last().unwrap();
        assert_eq!(result.message_key, "action.undoGone");
        assert!(state.undo_stack.is_empty());
        assert_eq!(files(&album)["a.jpg"], "album/a.jpg");
    }
}

#[test]
fn an_undo_that_only_lost_a_part_is_not_forgotten() {
    let dir = tempfile::tempdir().unwrap();
    let album = album(dir.path(), "album", &["a.heic", "a.mov", "b.jpg"]);
    let mut state = open(&dir.path().join("data"), &album);
    state.trash_current().unwrap();
    let hidden = dir.path().join("a.mov");
    fs::rename(album.join("_deleted/a.mov"), &hidden).unwrap();
    let before = files(&album);

    let result = state.undo_last().unwrap();
    assert!(!result.success);
    assert_eq!(result.message_key, "action.undoMissing");
    assert_eq!(result.message_args["name"], "a.mov");
    assert_eq!(files(&album), before);

    fs::rename(&hidden, album.join("_deleted/a.mov")).unwrap();
    assert!(state.undo_last().unwrap().success);
    assert_eq!(files(&album).len(), 3);
}

/// Killed after moving some files, or all of them, and before saving.
#[test]
fn an_undo_that_was_cut_short_is_finished_the_next_time() {
    for already_back in [&["a.heic"][..], &["a.heic", "a.mov"]] {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let album = album(dir.path(), "album", &["a.heic", "a.mov", "b.jpg", "c.jpg"]);
        let mut state = open(&data, &album);
        let start = files(&album);
        state.trash_current().unwrap();
        drop(state);
        for name in already_back {
            fs::rename(album.join("_deleted").join(name), album.join(name)).unwrap();
        }

        let mut state = open(&data, &album);
        let result = state.undo_last().unwrap();
        assert_eq!(result.message_key, "action.undone");
        assert_eq!(files(&album), start);
        assert_eq!(state.items.len(), 3);
        assert_eq!(state.stats.trashed, 0);
        assert!(state.undo_stack.is_empty());
    }
}

// --- Pointing a workspace to the wrong folder --------------------------------

#[test]
fn undo_after_locating_the_wrong_album_does_not_touch_its_files() {
    let dir = tempfile::tempdir().unwrap();
    let first = album(dir.path(), "first", &["a.jpg", "b.jpg"]);
    // Same names, so it can pass for the album.
    let wrong = album(
        dir.path(),
        "wrong",
        &["a.jpg", "beach.jpg", "beach_001.jpg"],
    );
    let mut state = open(&dir.path().join("data"), &first);
    state.rename_current("beach").unwrap();
    let id = state.workspace_id.clone().unwrap();
    let before = files(&wrong);

    let state = Mutex::new(state);
    relocate(&state, &id, &wrong, false).unwrap();
    let mut state = state.into_inner().unwrap();
    assert!(!state.undo_last().unwrap().success);
    assert_eq!(files(&wrong), before);
}

#[test]
fn a_folder_without_any_known_file_needs_confirmation() {
    for is_open in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let first = album(dir.path(), "first", &["a.jpg", "b.jpg"]);
        let other = album(dir.path(), "other", &["x.jpg"]);
        let mut state = open(&dir.path().join("data"), &first);
        state.trash_current().unwrap();
        let id = state.workspace_id.clone().unwrap();
        if !is_open {
            state.close_workspace().unwrap();
        }

        let state = Mutex::new(state);
        let error = relocate(&state, &id, &other, false).unwrap_err();
        assert_eq!(error, storage::DIFFERENT_ALBUM);
        let storage = state.lock().unwrap().storage.clone();
        assert_eq!(storage.workspace(&id).unwrap().path, text(&first));

        relocate(&state, &id, &other, true).unwrap();
        assert_eq!(storage.workspace(&id).unwrap().path, text(&other));
    }
}

#[test]
fn a_workspace_that_knows_no_files_can_be_located_anywhere() {
    let dir = tempfile::tempdir().unwrap();
    let empty = album(dir.path(), "empty", &[]);
    let never_opened = album(dir.path(), "never opened", &["a.jpg"]);
    let state = open(&dir.path().join("data"), &empty);
    let opened = state.workspace_id.clone().unwrap();
    let folder = Folder::probe(&never_opened).unwrap();
    let added = state.storage.add_workspace(&folder).unwrap().id;
    let state = Mutex::new(state);
    for (id, name) in [(opened, "one"), (added, "two")] {
        let place = album(dir.path(), name, &["x.jpg"]);
        relocate(&state, &id, &place, false).unwrap();
    }
}

#[test]
fn an_album_with_another_history_needs_confirmation_and_the_history_is_archived() {
    for is_open in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let first = album(dir.path(), "first", &["a.jpg", "b.jpg"]);
        let mut state = open(&data, &first);
        state.trash_current().unwrap();
        let id = state.workspace_id.clone().unwrap();
        if !is_open {
            state.close_workspace().unwrap();
        }
        // Moved, and then used with 0.2.0.
        let moved = dir.path().join("moved");
        fs::rename(&first, &moved).unwrap();
        let old_session = leave_old_session(&moved);

        let state = Mutex::new(state);
        let error = relocate(&state, &id, &moved, false).unwrap_err();
        assert_eq!(error, storage::OTHER_SESSION);
        assert_eq!(fs::read_to_string(&old_session).unwrap(), OLD_SESSION);

        relocate(&state, &id, &moved, true).unwrap();
        let mut state = state.into_inner().unwrap();
        state.open_folder(moved.clone()).unwrap();
        assert_eq!(state.workspace_id.as_ref(), Some(&id));
        assert_eq!(state.undo_stack.len(), 1);
        assert!(state.storage.has_unused_session(&id));
        assert!(!old_session.exists());
        assert!(state.undo_last().unwrap().success);
        assert_eq!(files(&moved)["a.jpg"], "first/a.jpg");
    }
}

/// The last folder of 0.2.0 is on the list before it is opened for the first
/// time. If its drive letter changed, its history is still in the album.
#[test]
fn an_album_never_opened_here_is_located_and_its_old_history_imported() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    fs::create_dir(&data).unwrap();
    let last = serde_json::json!({ "last_folder_path": dir.path().join("old place") });
    fs::write(data.join("settings.json"), last.to_string()).unwrap();
    let album = album(dir.path(), "Album", &["IMG_0006.jpg", "IMG_0007.jpg"]);
    leave_old_session(&album);
    let state = AppState::new(data);
    let id = state.storage.workspaces().unwrap()[0].id.clone();

    let state = Mutex::new(state);
    relocate(&state, &id, &album, false).unwrap();
    let mut state = state.into_inner().unwrap();
    state.open_now(&Request::Known(id.clone())).unwrap();
    assert_eq!(state.undo_stack.len(), 5);
    assert!(!state.storage.has_unused_session(&id));
}

// --- Batches that end without their workspace --------------------------------

/// An album where a batch replaced `a.jpg`, and what the batch reports.
fn converted_album(dir: &Path) -> (PathBuf, Vec<BatchReplacement>) {
    let album = album(dir, "album", &["a.jpg", "b.jpg", "a.bak"]);
    let replaced = vec![replacement(&album, "a.bak", "a.jpg", "a.jpg")];
    (album, replaced)
}

fn replacement(album: &Path, backup: &str, original: &str, converted: &str) -> BatchReplacement {
    BatchReplacement {
        backup_path: text(&album.join(backup)),
        original_path: text(&album.join(original)),
        converted_path: text(&album.join(converted)),
        converted_file: Fingerprint::of(&album.join(converted)).ok(),
        note: None,
    }
}

fn job(workspace: Option<&WorkspaceId>, replaced: &[BatchReplacement]) -> BatchJobStatus {
    BatchJobStatus {
        running: false,
        workspace_id: workspace.cloned(),
        replacements: replaced.to_vec(),
        ..new_job_status("job".into(), Vec::new(), None, true)
    }
}

/// Someone saved another file under the name of the result, or edited it.
#[test]
fn undoing_a_conversion_only_deletes_what_it_wrote() {
    for remembers in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let names = ["a.bak", "b.bak", "c.bak", "a.webp", "b.jpg", "c.webp"];
        let album = album(dir.path(), "album", &names);
        let mut state = open(&dir.path().join("data"), &album);
        let id = state.workspace_id.clone();
        let mut replaced = [
            replacement(&album, "a.bak", "a.jpg", "a.webp"),
            replacement(&album, "b.bak", "b.jpg", "b.jpg"),
            replacement(&album, "c.bak", "c.jpg", "c.webp"),
        ];
        if !remembers {
            // Written by 0.2.0.
            replaced
                .iter_mut()
                .for_each(|item| item.converted_file = None);
        }
        state.record_batch(&job(id.as_ref(), &replaced)).unwrap();
        for name in ["a.webp", "b.jpg", "a.jpg"] {
            fs::write(album.join(name), format!("another {name}")).unwrap();
        }

        let result = state.undo_last().unwrap();

        assert!(result.success);
        assert_eq!(result.message_key, "action.undoneKeptMany");
        assert_eq!(result.message_args["count"], "2");
        assert_eq!(result.message_args["name"], "a (2).jpg");
        let mut expected = BTreeMap::from([
            ("a.jpg", "album/a.bak"),
            ("b.jpg", "album/b.bak"),
            ("c.jpg", "album/c.bak"),
            ("a (2).jpg", "another a.jpg"),
            ("b (2).jpg", "another b.jpg"),
            // Not in the way of anything.
            ("a.webp", "another a.webp"),
        ]);
        if !remembers {
            expected.insert("c.webp", "album/c.webp");
        }
        let expected: BTreeMap<String, String> = expected
            .into_iter()
            .map(|(name, content)| (name.to_string(), content.to_string()))
            .collect();
        assert_eq!(files(&album), expected);
        assert_eq!(state.items.len(), expected.len());
    }
}

#[test]
fn a_batch_is_undone_from_the_workspace_it_was_started_in() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let (first, replaced) = converted_album(dir.path());
    let other = album(dir.path(), "other", &["x.jpg"]);
    let mut state = open(&data, &first);
    let id = state.workspace_id.clone();
    // Finalising can be repeated: open, with another one open, and with none.
    assert_eq!(state.record_batch(&job(id.as_ref(), &replaced)), Ok(true));
    state.open_folder(other).unwrap();
    assert_eq!(state.record_batch(&job(id.as_ref(), &replaced)), Ok(true));
    assert!(state.undo_stack.is_empty());
    state.close_workspace().unwrap();
    assert_eq!(state.record_batch(&job(id.as_ref(), &replaced)), Ok(true));
    drop(state);

    let mut state = open(&data, &first);
    assert_eq!(state.undo_stack.len(), 1);
    assert!(state.undo_last().unwrap().success);
    assert_eq!(files(&first)["a.jpg"], "album/a.bak");
}

#[test]
fn a_batch_registers_in_a_closed_workspace_it_was_never_recorded_in() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let (first, replaced) = converted_album(dir.path());
    let mut state = open(&data, &first);
    let id = state.workspace_id.clone();
    state.close_workspace().unwrap();
    assert_eq!(state.record_batch(&job(id.as_ref(), &replaced)), Ok(true));

    state.open_folder(first.clone()).unwrap();
    assert!(state.undo_last().unwrap().success);
    assert_eq!(files(&first)["a.jpg"], "album/a.bak");
}

#[test]
fn a_batch_that_cannot_be_recorded_is_not_finished() {
    for is_open in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let (first, replaced) = converted_album(dir.path());
        let mut state = open(&data, &first);
        let id = state.workspace_id.clone().unwrap();
        if !is_open {
            state.close_workspace().unwrap();
        }
        let fault = inject(&session_file(&data, &id), Fault::Fails);
        assert!(state.record_batch(&job(Some(&id), &replaced)).is_err());
        drop(fault);

        assert_eq!(state.record_batch(&job(Some(&id), &replaced)), Ok(true));
        drop(state);
        assert_eq!(open(&data, &first).undo_stack.len(), 1);
    }
}

#[test]
fn a_batch_without_a_workspace_keeps_the_backups_and_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let (first, replaced) = converted_album(dir.path());
    let before = files(&first);
    let mut state = open(&dir.path().join("data"), &first);
    let removed = WorkspaceId::parse("removed");
    assert_eq!(state.record_batch(&job(None, &replaced)), Ok(false));
    assert_eq!(
        state.record_batch(&job(removed.as_ref(), &replaced)),
        Ok(false)
    );
    assert!(state.undo_stack.is_empty());
    assert_eq!(files(&first), before);
    // Nothing was replaced, so there is nothing to say.
    assert_eq!(state.record_batch(&job(None, &[])), Ok(true));
}

/// The file has the longest name there can be, so neither ` (2)` nor a
/// temporary prefix fits.
#[test]
fn files_with_very_long_names_make_way_too() {
    let dir = tempfile::tempdir().unwrap();
    let long = |extension: &str| format!("{}.{extension}", "n".repeat(250));
    let (original, converted) = (long("jpg"), long("webp"));
    let album = album(dir.path(), "album", &["a.bak", &converted]);
    let mut state = open(&dir.path().join("data"), &album);
    let id = state.workspace_id.clone();
    let replaced = [replacement(&album, "a.bak", &original, &converted)];
    state.record_batch(&job(id.as_ref(), &replaced)).unwrap();
    fs::write(album.join(&original), "another photo").unwrap();

    let result = state.undo_last().unwrap();
    assert_eq!(result.message_key, "action.undoneKept");
    let after = files(&album);
    assert_eq!(after[&original], "album/a.bak");
    assert_eq!(after[&result.message_args["name"]], "another photo");
    assert_eq!(after.len(), 2);
}

/// Recorded, but the app closed before it could forget the batch.
#[test]
fn a_batch_that_was_already_undone_is_not_recorded_again() {
    for is_open in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let (first, replaced) = converted_album(dir.path());
        let mut state = open(&dir.path().join("data"), &first);
        let id = state.workspace_id.clone();
        state.record_batch(&job(id.as_ref(), &replaced)).unwrap();
        assert!(state.undo_last().unwrap().success);
        fs::rename(first.join("a.jpg"), first.join("moved.jpg")).unwrap();
        if !is_open {
            state.close_workspace().unwrap();
        }
        assert_eq!(state.record_batch(&job(id.as_ref(), &replaced)), Ok(true));
        state.open_folder(first).unwrap();
        assert!(state.undo_stack.is_empty());
    }
}

/// The backups of a disk that is not there are not known to be gone.
#[test]
fn a_batch_is_recorded_while_its_album_is_disconnected() {
    let dir = tempfile::tempdir().unwrap();
    let (first, replaced) = converted_album(dir.path());
    let mut state = open(&dir.path().join("data"), &first);
    let id = state.workspace_id.clone();
    state.close_workspace().unwrap();
    let away = dir.path().join("away");
    fs::rename(&first, &away).unwrap();
    assert_eq!(state.record_batch(&job(id.as_ref(), &replaced)), Ok(true));
    fs::rename(&away, &first).unwrap();
    state.open_folder(first).unwrap();
    assert!(state.undo_last().unwrap().success);
}

#[test]
fn a_batch_follows_its_album_to_another_place() {
    for is_open in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let (first, replaced) = converted_album(dir.path());
        let mut state = open(&dir.path().join("data"), &first);
        let id = state.workspace_id.clone().unwrap();
        if !is_open {
            state.close_workspace().unwrap();
        }
        let batch = BatchJobStatus {
            workspace_root: Some(text(&first)),
            ..job(Some(&id), &replaced)
        };
        let moved = dir.path().join("moved");
        fs::rename(&first, &moved).unwrap();
        let state = Mutex::new(state);
        relocate(&state, &id, &moved, false).unwrap();
        let mut state = state.into_inner().unwrap();

        assert_eq!(state.record_batch(&batch), Ok(true));
        state.open_folder(moved.clone()).unwrap();
        assert!(state.undo_last().unwrap().success);
        assert_eq!(files(&moved)["a.jpg"], "album/a.bak");
    }
}

#[test]
fn a_batch_waits_for_a_damaged_session_and_says_what_to_do() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let (first, replaced) = converted_album(dir.path());
    let mut state = open(&data, &first);
    let id = state.workspace_id.clone().unwrap();
    state.close_workspace().unwrap();
    fs::write(session_file(&data, &id), "{ half").unwrap();
    let error = state.record_batch(&job(Some(&id), &replaced)).unwrap_err();
    assert_eq!(error, storage::CLOSED_SESSION_CORRUPT);
    state.open_folder(first).unwrap();
    assert_eq!(state.record_batch(&job(Some(&id), &replaced)), Ok(true));
    assert_eq!(state.undo_stack.len(), 1);
}

// --- Rebuilding the list of folders ------------------------------------------

#[cfg(windows)]
#[test]
fn a_rebuilt_list_does_not_mix_two_memory_cards() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let card = album(dir.path(), "DCIM", &["a.jpg", "b.jpg"]);
    let mut state = open(&data, &card);
    let first = state.workspace_id.clone().unwrap();
    state.trash_current().unwrap();
    state.close_workspace().unwrap();
    // As if the first one had been a disk with another serial number, and the
    // last one used.
    let file = session_file(&data, &first);
    let mut session: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert!(session["identity"]["volume"].is_u64());
    session["identity"]["volume"] = 1.into();
    session["saved_at"] = "2099-01-01T00:00:00.000Z".into();
    fs::write(&file, session.to_string()).unwrap();
    let as_other_disk = |entry: &mut storage::Workspace| entry.identity.volume = Some(1);
    let changed = state.storage.change_workspace(&first, as_other_disk);
    changed.unwrap();
    state.open_folder(card.clone()).unwrap();
    let second = state.workspace_id.clone();
    assert_ne!(second.as_ref(), Some(&first));
    drop(state);

    fs::write(data.join("workspaces.json"), "{ half").unwrap();
    let state = open(&data, &card);
    assert_eq!(state.workspace_id, second);
    assert!(state.undo_stack.is_empty());
}

#[cfg(windows)]
#[test]
fn a_list_is_not_rebuilt_without_the_sessions_that_cannot_be_read() {
    use std::os::windows::fs::OpenOptionsExt;

    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let first = album(dir.path(), "first", &["a.jpg", "b.jpg"]);
    let second = album(dir.path(), "second", &["a.jpg"]);
    let mut state = open(&data, &first);
    state.trash_current().unwrap();
    let id = state.workspace_id.clone().unwrap();
    drop(state);
    fs::write(data.join("workspaces.json"), "{ half").unwrap();

    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(session_file(&data, &id))
        .unwrap();
    let mut state = AppState::new(data.clone());
    let error = state.open_folder(second.clone()).unwrap_err();
    assert_eq!(error, storage::UNREADABLE);
    drop(held);

    state.open_folder(second).unwrap();
    state.open_folder(first).unwrap();
    assert_eq!(state.undo_stack.len(), 1);
}

#[test]
fn a_session_of_a_newer_version_does_not_block_the_other_folders() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let first = album(dir.path(), "first", &["a.jpg"]);
    let second = album(dir.path(), "second", &["a.jpg"]);
    let id = open(&data, &first).workspace_id.clone().unwrap();
    for (newer, is_listed) in [
        (serde_json::json!({ "schema_version": 9 }), false),
        (
            serde_json::json!({ "schema_version": 9, "folder_path": first }),
            true,
        ),
    ] {
        let newer = newer.to_string();
        fs::write(session_file(&data, &id), &newer).unwrap();
        fs::write(data.join("workspaces.json"), "{ half").unwrap();
        let mut state = AppState::new(data.clone());
        state.open_folder(second.clone()).unwrap();
        assert!(notice_keys(&state).contains(&"storage.newerSessionKept".to_string()));
        assert_eq!(state.storage.workspace(&id).is_ok(), is_listed);
        if is_listed {
            let error = state.open_folder(first.clone()).unwrap_err();
            assert_eq!(error, storage::NEWER_VERSION);
        }
        let kept = fs::read_to_string(session_file(&data, &id)).unwrap();
        assert_eq!(kept, newer);
    }
}

// --- Removing ----------------------------------------------------------------

#[test]
fn removing_a_workspace_warns_about_a_history_that_was_never_used() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let album = album(dir.path(), "Album", &["IMG_0006.jpg", "IMG_0007.jpg"]);
    drop(open(&data, &album));
    // 0.2.0 is used again on the same album.
    leave_old_session(&album);
    let mut state = open(&data, &album);
    let id = state.workspace_id.clone().unwrap();
    let archive = session_file(&data, &id)
        .with_file_name("imported")
        .join("quick-media-organizer-1.unused.json");
    assert_eq!(fs::read_to_string(&archive).unwrap(), OLD_SESSION);

    let error = state.remove_workspace(&id, false).unwrap_err();
    assert_eq!(error, storage::UNUSED_SESSION);
    assert_eq!(state.workspace_id.as_ref(), Some(&id));
    assert!(archive.exists());
    state.remove_workspace(&id, true).unwrap();
    assert!(!archive.exists());
}

#[test]
fn an_imported_history_does_not_need_that_warning() {
    let dir = tempfile::tempdir().unwrap();
    let album = album(dir.path(), "Album", &["IMG_0006.jpg", "IMG_0007.jpg"]);
    leave_old_session(&album);
    let mut state = open(&dir.path().join("data"), &album);
    assert_eq!(state.undo_stack.len(), 5);
    let id = state.workspace_id.clone().unwrap();
    state.remove_workspace(&id, false).unwrap();
}

#[test]
fn removing_or_locating_another_workspace_does_not_cancel_an_opening() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = AppState::new(dir.path().join("data"));
    let add = |name: &str| {
        let folder = Folder::probe(&album(dir.path(), name, &["a.jpg"])).unwrap();
        state.storage.add_workspace(&folder).unwrap()
    };
    let (opening, removed, located) = (add("opening"), add("removed"), add("located"));

    for request in [
        Request::Known(opening.id.clone()),
        Request::Path(PathBuf::from(&opening.path)),
    ] {
        state.opening = Some(request);
        let ticket = state.open_requests;
        let place = album(dir.path(), "moved", &["a.jpg"]);
        let locked = Mutex::new(state);
        relocate(&locked, &located.id, &place, false).unwrap();
        state = locked.into_inner().unwrap();
        let _ = state.remove_workspace(&removed.id, false);
        assert_eq!(state.open_requests, ticket);
    }

    let ticket = state.open_requests;
    state.remove_workspace(&opening.id, false).unwrap();
    assert_ne!(state.open_requests, ticket);
}

// --- Failures at the last moment ----------------------------------------------

#[test]
fn an_opening_that_fails_at_the_last_step_keeps_the_history_of_the_open_one() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let first = album(dir.path(), "first", &["a.jpg", "b.jpg"]);
    let second = album(dir.path(), "second", &["x.jpg"]);
    let mut state = open(&data, &first);
    state.trash_current().unwrap();
    let id = state.workspace_id.clone();

    // Everything is read and the session is written: registering it fails.
    let fault = inject(&data.join("workspaces.json"), Fault::Fails);
    assert!(state.open_folder(second).is_err());
    drop(fault);
    assert_eq!(state.workspace_id, id);
    assert_eq!(state.undo_stack.len(), 1);
    assert_eq!(fs::read_dir(data.join("workspaces")).unwrap().count(), 1);
    drop(state);
    assert!(open(&data, &first).undo_last().unwrap().success);
}

#[test]
fn a_damaged_session_of_the_app_is_kept_aside_and_mentioned() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let album = album(dir.path(), "album", &["a.jpg"]);
    let id = open(&data, &album).workspace_id.clone().unwrap();
    let session = session_file(&data, &id);
    fs::write(&session, "{ half").unwrap();

    let state = open(&data, &album);
    assert_eq!(notice_keys(&state), ["storage.sessionCorrupt"]);
    let kept = session.with_file_name("session.json.corrupt");
    assert_eq!(fs::read_to_string(kept).unwrap(), "{ half");
}

/// A disk can say that it wrote something and not have done it.
#[test]
fn the_old_session_is_only_deleted_after_reading_its_copy_back() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let album = album(dir.path(), "Album", &["IMG_0006.jpg", "IMG_0007.jpg"]);
    let old_session = leave_old_session(&album);
    let folder = Folder::probe(&album).unwrap();
    let mut state = AppState::new(data.clone());
    let id = state.storage.add_workspace(&folder).unwrap().id;
    let session = session_file(&data, &id);
    let archive = session.with_file_name("imported/quick-media-organizer-1.json");

    for damaged in [&archive, &session] {
        let fault = inject(damaged, Fault::Truncates);
        assert!(state.open_folder(album.clone()).is_err());
        assert_eq!(fs::read_to_string(&old_session).unwrap(), OLD_SESSION);
        drop(fault);
    }
    state.open_folder(album).unwrap();
    assert_eq!(state.undo_stack.len(), 5);
}

#[test]
fn locating_the_open_workspace_does_not_cancel_opening_another() {
    let dir = tempfile::tempdir().unwrap();
    let first = album(dir.path(), "first", &["a.jpg"]);
    let other = album(dir.path(), "other", &["a.jpg"]);
    let moved = album(dir.path(), "moved", &["a.jpg"]);
    let mut state = open(&dir.path().join("data"), &first);
    let id = state.workspace_id.clone().unwrap();
    state.opening = Some(Request::Path(other));
    let ticket = state.open_requests;
    let state = Mutex::new(state);
    relocate(&state, &id, &moved, false).unwrap();
    assert_eq!(state.lock().unwrap().open_requests, ticket);
}

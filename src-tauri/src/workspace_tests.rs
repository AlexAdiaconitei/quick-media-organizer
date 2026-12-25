//! What must hold for the user's folders and history, driven through
//! `AppState` the way the commands do.

use crate::state::AppState;
use crate::storage::json::faults::{inject, Fault};
use crate::storage::{self, WorkspaceId};
use crate::workspaces::{relocate, Request};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

fn album(parent: &Path, name: &str, files: &[&str]) -> PathBuf {
    let album = parent.join(name);
    fs::create_dir_all(&album).unwrap();
    for file in files {
        let path = album.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, file).unwrap();
    }
    album
}

/// H4: opening used to clear the undo stack, counters and processed files
/// before it knew whether the folder could be opened.
#[test]
fn a_folder_that_cannot_be_opened_keeps_the_history_of_the_open_one() {
    let dir = tempfile::tempdir().unwrap();
    let first = album(dir.path(), "first", &["a.jpg", "b.jpg", "c.jpg"]);
    let mut state = AppState::new(dir.path().join("data"));
    state.open_folder(first.clone()).unwrap();
    state.trash_current().unwrap();

    assert!(state.open_folder(dir.path().join("missing")).is_err());
    assert_eq!(state.undo_stack.len(), 1);
    assert_eq!(state.stats.trashed, 1);
    assert_eq!(state.folder_path.as_deref(), Some(first.as_path()));

    // The next action used to save the emptied history over the real one.
    state.skip(1).unwrap();
    drop(state);
    let mut state = AppState::new(dir.path().join("data"));
    state.open_folder(first.clone()).unwrap();
    state.undo_last().unwrap();
    assert!(first.join("a.jpg").is_file());
}

/// H3: a folder with nothing left used to be an error.
#[test]
fn an_empty_folder_opens_as_finished_and_leaves_the_previous_history_alone() {
    let dir = tempfile::tempdir().unwrap();
    let first = album(dir.path(), "first", &["a.jpg", "b.jpg"]);
    let empty = album(dir.path(), "empty", &[]);
    let mut state = AppState::new(dir.path().join("data"));
    state.open_folder(first.clone()).unwrap();
    state.trash_current().unwrap();

    state.open_folder(empty).unwrap();
    let frontend = state.to_frontend_state();
    assert_eq!(frontend.total, 0);
    assert!(frontend.session_complete);

    state.open_folder(first.clone()).unwrap();
    state.undo_last().unwrap();
    assert!(first.join("a.jpg").is_file());
}

/// H11: an unreadable session used to be ignored and then overwritten.
#[test]
fn a_session_that_cannot_be_read_is_kept_aside() {
    let dir = tempfile::tempdir().unwrap();
    let first = album(
        dir.path(),
        "first",
        &["a.jpg", ".quick-media-organizer/session.json"],
    );
    let data = dir.path().join("data");
    AppState::new(data.clone()).open_folder(first).unwrap();

    let kept = walkdir::WalkDir::new(&data)
        .into_iter()
        .filter_map(Result::ok)
        .any(|entry| entry.file_name().to_string_lossy().contains(".corrupt"));
    assert!(kept, "the unreadable session was thrown away");
}

#[test]
fn opening_and_organizing_creates_nothing_inside_the_album() {
    let dir = tempfile::tempdir().unwrap();
    let first = album(dir.path(), "first", &["a.jpg", "b.jpg", "c.jpg"]);
    let mut state = AppState::new(dir.path().join("data"));
    state.open_folder(first.clone()).unwrap();
    state.rename_current("beach").unwrap();
    state.skip(1).unwrap();
    state.undo_last().unwrap();
    state.rename_current("beach").unwrap();

    let mut names: Vec<String> = fs::read_dir(&first)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    names.sort();
    assert_eq!(names, ["b.jpg", "beach_001.jpg", "c.jpg"]);
}

fn open(data: &Path, album: &Path) -> AppState {
    let mut state = AppState::new(data.to_path_buf());
    state.open_folder(album.to_path_buf()).unwrap();
    state
}

fn notices(state: &AppState) -> Vec<String> {
    let notices = state.storage.notices.take();
    notices.into_iter().map(|notice| notice.key).collect()
}

fn session_file(data: &Path, state: &AppState) -> PathBuf {
    let id = state.workspace_id.as_ref().unwrap();
    data.join("workspaces")
        .join(id.as_str())
        .join("session.json")
}

/// Every file below `root` with its contents, by relative path.
fn files(root: &Path) -> BTreeMap<String, String> {
    walkdir::WalkDir::new(root)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file())
        .map(|entry| {
            let name = entry.path().strip_prefix(root).unwrap();
            (
                name.to_string_lossy().replace('\\', "/"),
                fs::read_to_string(entry.path()).unwrap(),
            )
        })
        .collect()
}

// --- Sessions from older versions ----------------------------------------
//
// The fixtures were written by the code of those versions, run on an album at
// C:\qmo-s1-fixture\Album. `album.json` is what was left in it: each file
// holds the name it had at the beginning. No released version wrote to
// `.quick-photo-organizer`; v0.1.0 already only read it, so its own format is
// the closest there is.

const V0_2_0: (&str, &str) = (
    include_str!("storage/fixtures/v0.2.0/album.json"),
    include_str!("storage/fixtures/v0.2.0/session.json"),
);
const V0_1_0: (&str, &str) = (
    include_str!("storage/fixtures/v0.1.0/album.json"),
    include_str!("storage/fixtures/v0.1.0/session.json"),
);
const NEW_DIR: &str = ".quick-media-organizer";
const OLD_DIR: &str = ".quick-photo-organizer";

fn old_album(parent: &Path, (tree, session): (&str, &str), session_dir: &str) -> PathBuf {
    let album = parent.join("Album");
    let mut tree: BTreeMap<String, String> = serde_json::from_str(tree).unwrap();
    tree.insert(format!("{session_dir}/session.json"), session.to_string());
    for (name, contents) in tree {
        let path = album.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    album
}

fn undo_everything(state: &mut AppState) {
    while !state.undo_stack.is_empty() {
        let result = state.undo_last().unwrap();
        assert!(result.success, "{}", result.message_key);
    }
}

/// Except that 0.2.0 did not say how it left a converted file. It could be
/// another one by now, so it stays.
fn assert_as_it_was_at_the_beginning(album: &Path) {
    let expected: BTreeMap<String, String> = (1..=9)
        .map(|number| format!("IMG_{number:04}.jpg"))
        .map(|name| (name.clone(), name))
        .collect();
    let mut found = files(album);
    if let Some(converted) = found.remove("IMG_0009.webp") {
        assert_eq!(converted, "converted");
    }
    assert_eq!(found, expected);
}

#[test]
fn a_session_from_0_2_0_moves_to_the_app_with_its_whole_history() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let album = old_album(dir.path(), V0_2_0, NEW_DIR);

    let mut state = open(&data, &album);
    assert_eq!(state.undo_stack.len(), 5);
    assert_eq!(state.stats.moved, 2);
    assert_eq!(state.current_item().unwrap().file_name, "IMG_0006.jpg");
    assert!(notices(&state).is_empty());

    assert!(!album.join(NEW_DIR).join("session.json").exists());
    let backup = "batch-backups/IMG_0009_20260829_101500.jpg";
    assert!(
        album.join(NEW_DIR).join(backup).is_file(),
        "undo still needs the backup where it was"
    );
    let stored = fs::read_to_string(session_file(&data, &state)).unwrap();
    assert!(!stored.contains("qmo-s1-fixture"), "{stored}");

    // The numbering goes on after beach_001 instead of starting over.
    state.rename_current("beach").unwrap();
    assert!(album.join("beach_002.jpg").is_file());

    drop(state);
    undo_everything(&mut open(&data, &album));
    assert_as_it_was_at_the_beginning(&album);
}

#[test]
fn a_session_from_quick_photo_organizer_moves_to_the_app() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let album = old_album(dir.path(), V0_1_0, OLD_DIR);

    let mut state = open(&data, &album);
    assert_eq!(state.undo_stack.len(), 4);
    assert_eq!(state.current_item().unwrap().file_name, "IMG_0005.jpg");
    assert!(!album.join(OLD_DIR).exists());
    undo_everything(&mut state);
    assert_as_it_was_at_the_beginning(&album);
}

#[test]
fn with_both_old_folders_the_newer_format_wins_and_the_other_is_archived() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let album = old_album(dir.path(), V0_2_0, NEW_DIR);
    fs::create_dir(album.join(OLD_DIR)).unwrap();
    fs::write(album.join(OLD_DIR).join("session.json"), V0_1_0.1).unwrap();

    let state = open(&data, &album);

    assert_eq!(state.undo_stack.len(), 5);
    assert!(!album.join(OLD_DIR).exists());
    let imported = files(&session_file(&data, &state).with_file_name("imported"));
    assert_eq!(imported["quick-media-organizer-1.json"], V0_2_0.1);
    assert_eq!(imported["quick-photo-organizer-1.unused.json"], V0_1_0.1);
}

#[test]
fn an_import_that_cannot_finish_leaves_the_album_as_it_was_and_can_be_repeated() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let album = old_album(dir.path(), V0_2_0, NEW_DIR);
    let before = files(&album);

    // Each of these stops the import one step later than the previous one.
    let fail = |folder: bool| {
        let mut state = AppState::new(data.clone());
        let obstacle = data.join("workspaces");
        let fault = (!folder).then(|| inject(&data.join("workspaces.json"), Fault::Fails));
        if folder {
            fs::write(&obstacle, "a file where the folder goes").unwrap();
        }
        assert!(state.open_folder(album.clone()).is_err());
        assert!(state.folder_path.is_none());
        assert_eq!(files(&album), before);
        drop((state, fault));
        if folder {
            fs::remove_file(&obstacle).unwrap();
        }
    };
    fail(true);
    fail(false);

    undo_everything(&mut open(&data, &album));
    assert_as_it_was_at_the_beginning(&album);
}

/// The process died between saving the session and registering it.
#[test]
fn an_import_cut_short_before_registering_is_done_again() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let album = old_album(dir.path(), V0_2_0, NEW_DIR);
    let legacy = album.join(NEW_DIR).join("session.json");
    drop(open(&data, &album));
    fs::write(&legacy, V0_2_0.1).unwrap();
    fs::write(
        data.join("workspaces.json"),
        r#"{"schema_version":1,"workspaces":[]}"#,
    )
    .unwrap();

    let mut state = open(&data, &album);
    assert!(!legacy.exists());
    undo_everything(&mut state);
    assert_as_it_was_at_the_beginning(&album);
}

/// The process died before deleting the old file, or the album is read-only.
#[test]
fn an_old_session_already_imported_never_replaces_the_current_one() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let album = old_album(dir.path(), V0_2_0, NEW_DIR);
    let legacy = album.join(NEW_DIR).join("session.json");
    let mut state = open(&data, &album);
    state.trash_current().unwrap();
    drop(state);
    fs::write(&legacy, V0_2_0.1).unwrap();

    let state = open(&data, &album);
    assert_eq!(state.undo_stack.len(), 6);
    assert!(!legacy.exists());
    assert!(notices(&state).is_empty());
}

#[test]
fn what_an_older_version_saved_after_the_import_is_kept_and_mentioned() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let album = old_album(dir.path(), V0_2_0, NEW_DIR);
    let legacy = album.join(NEW_DIR).join("session.json");
    drop(open(&data, &album));
    fs::write(&legacy, V0_1_0.1).unwrap();

    let state = open(&data, &album);
    assert_eq!(state.undo_stack.len(), 5);
    assert_eq!(notices(&state), ["storage.legacySessionKept"]);
    let imported = files(&session_file(&data, &state).with_file_name("imported"));
    assert_eq!(imported["quick-media-organizer-1.unused.json"], V0_1_0.1);
    drop(state);
    assert!(notices(&open(&data, &album)).is_empty(), "said only once");
}

#[test]
fn an_unreadable_old_session_falls_back_to_the_older_folder_like_0_2_0_did() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let album = old_album(dir.path(), V0_1_0, OLD_DIR);
    fs::create_dir(album.join(NEW_DIR)).unwrap();
    fs::write(album.join(NEW_DIR).join("session.json"), "{ half").unwrap();

    let state = open(&data, &album);
    assert_eq!(state.undo_stack.len(), 4);
    assert_eq!(notices(&state), ["storage.sessionCorrupt"]);
    let imported = files(&session_file(&data, &state).with_file_name("imported"));
    assert_eq!(imported["quick-media-organizer-1.json.corrupt"], "{ half");
}

#[test]
fn the_last_folder_of_0_2_0_is_on_the_list_the_first_time_only() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let album = old_album(dir.path(), V0_2_0, NEW_DIR);
    let elsewhere = dir.path().join("unplugged").to_string_lossy().to_string();
    fs::create_dir(&data).unwrap();
    for last in [&album.to_string_lossy().to_string(), &elsewhere] {
        let settings = serde_json::json!({ "last_folder_path": last });
        fs::write(data.join("settings.json"), settings.to_string()).unwrap();
        let state = AppState::new(data.clone());
        let listed = state.storage.workspaces().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "Album");
        assert_eq!(listed[0].last_opened_at, None);
    }

    let mut state = AppState::new(data);
    let listed = state.storage.workspaces().unwrap().remove(0);
    state.open_now(&Request::Known(listed.id.clone())).unwrap();
    assert_eq!(state.undo_stack.len(), 5);
    assert_eq!(state.workspace_id, Some(listed.id));
}

// --- The album moves, or is spelled in another way -------------------------

#[test]
fn undo_works_after_the_album_is_moved_and_located() {
    for reopen_first in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let album = album(dir.path(), "before", &["a.jpg", "b.jpg", "c.jpg", "d.jpg"]);
        let mut state = open(&data, &album);
        state.rename_current("beach").unwrap();
        state.trash_current().unwrap();
        state
            .move_current_to_folder(Some("trips/lisbon".into()), None)
            .unwrap();
        let id = state.workspace_id.clone().unwrap();
        if reopen_first {
            state.close_workspace().unwrap();
        }

        let moved = dir.path().join("somewhere else");
        fs::rename(&album, &moved).unwrap();
        let state = Mutex::new(state);
        let info = relocate(&state, &id, &moved, false).unwrap();
        assert_eq!(info.path, moved.to_string_lossy());
        assert_eq!(info.name, "before", "the name is the user's");

        let mut state = state.into_inner().unwrap();
        if reopen_first {
            assert!(state.workspace_id.is_none());
            state.open_now(&Request::Known(id)).unwrap();
        }
        assert_eq!(state.folder_path.as_deref(), Some(moved.as_path()));
        assert_eq!(state.current_item().unwrap().file_name, "d.jpg");
        undo_everything(&mut state);
        let expected = ["a.jpg", "b.jpg", "c.jpg", "d.jpg"].map(|n| (n.into(), n.into()));
        assert_eq!(files(&moved), BTreeMap::from(expected));
        assert!(!album.exists());
    }
}

#[test]
fn an_album_cannot_be_located_where_another_one_is() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let first = album(dir.path(), "first", &["a.jpg"]);
    let second = album(dir.path(), "second", &["a.jpg"]);
    let id = open(&data, &first).workspace_id.clone().unwrap();
    let state = Mutex::new(open(&data, &second));

    let error = relocate(&state, &id, &second, false).unwrap_err();
    assert_eq!(error, storage::ALREADY_REGISTERED);
    let error = relocate(&state, &id, &dir.path().join("none"), false).unwrap_err();
    assert_eq!(error, storage::UNAVAILABLE);
    let known = state.lock().unwrap().storage.workspace(&id).unwrap();
    assert_eq!(known.path, first.to_string_lossy());
}

#[test]
fn one_folder_is_one_workspace_however_it_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let first = album(dir.path(), "Álbum", &["a.jpg", "b.jpg"]);
    let mut state = open(&data, &first);
    state.trash_current().unwrap();
    let id = state.workspace_id.clone();

    let text = first.to_string_lossy().to_string();
    let mut spellings = vec![
        format!("{text}{}", std::path::MAIN_SEPARATOR),
        first.join(".").to_string_lossy().to_string(),
    ];
    if cfg!(windows) {
        spellings.push(text.to_lowercase());
        spellings.push(text.replace('\\', "/"));
        // Administrative shares are not available everywhere.
        let share = format!(r"\\localhost\{}", text.replacen(':', "$", 1));
        if Path::new(&share).is_dir() {
            spellings.push(share);
        } else {
            eprintln!("skipping the network path: no administrative share");
        }
    }
    for spelling in spellings {
        state.open_folder(PathBuf::from(&spelling)).unwrap();
        assert_eq!(state.workspace_id, id, "{spelling}");
        assert_eq!(state.undo_stack.len(), 1, "{spelling}");
    }
    assert_eq!(state.storage.workspaces().unwrap().len(), 1);
    state.undo_last().unwrap();
    assert!(first.join("a.jpg").is_file());
}

#[cfg(windows)]
#[test]
fn another_memory_card_with_the_same_path_does_not_get_the_history_of_the_first() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let card = album(dir.path(), "DCIM", &["a.jpg", "b.jpg"]);
    let mut state = open(&data, &card);
    state.trash_current().unwrap();
    let id = state.workspace_id.clone().unwrap();
    state.close_workspace().unwrap();
    // As if it had been a disk with another serial number.
    state
        .storage
        .change_workspace(&id, |workspace| workspace.identity.volume = Some(1))
        .unwrap();

    let error = state.open_now(&Request::Known(id.clone())).unwrap_err();
    assert_eq!(error, storage::UNAVAILABLE);
    state.open_folder(card.clone()).unwrap();
    assert_ne!(state.workspace_id.as_ref(), Some(&id));
    assert!(state.undo_stack.is_empty());

    // The same disk after all, cloned or replaced: locating it is the way.
    let other = state.workspace_id.clone().unwrap();
    state.remove_workspace(&other, false).unwrap();
    let state = Mutex::new(state);
    relocate(&state, &id, &card, false).unwrap();
    let mut state = state.into_inner().unwrap();
    state.open_now(&Request::Known(id)).unwrap();
    assert_eq!(state.undo_stack.len(), 1);
}

// --- Saving ---------------------------------------------------------------

#[test]
fn skipping_is_saved_shortly_after_and_moving_files_right_away() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let album = album(dir.path(), "first", &["a.jpg", "b.jpg", "c.jpg", "d.jpg"]);
    let mut state = open(&data, &album);
    let file = session_file(&data, &state);
    let read = || fs::read_to_string(&file).unwrap();

    let opened = read();
    for _ in 0..2 {
        state.skip(1).unwrap();
    }
    assert_eq!(read(), opened, "grouped");
    let deadline = Instant::now() + Duration::from_secs(10);
    while read() == opened && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(read().contains(r#""current_index": 2"#));

    state.skip(-1).unwrap();
    state.trash_current().unwrap();
    assert!(read().contains("_deleted/b.jpg"));
}

#[test]
fn changing_workspace_or_closing_it_saves_what_was_grouped() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let first = album(dir.path(), "first", &["a.jpg", "b.jpg", "c.jpg"]);
    let second = album(dir.path(), "second", &["a.jpg", "b.jpg"]);
    let mut state = open(&data, &first);
    state.skip(1).unwrap();
    state.open_folder(second.clone()).unwrap();
    state.skip(1).unwrap();
    state.close_workspace().unwrap();
    assert!(state.to_frontend_state().folder_path.is_none());

    for album in [first, second] {
        state.open_folder(album).unwrap();
        assert_eq!(state.current_index, 1);
    }
    let summary = state.storage.workspaces().unwrap()[0].summary.clone();
    let summary = summary.unwrap();
    assert_eq!((summary.total, summary.pending), (2, 2));
    assert_eq!(summary.stats.skipped, 1);
}

#[test]
fn a_failed_save_is_shown_once_retried_and_blocks_leaving() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let first = album(dir.path(), "first", &["a.jpg", "b.jpg", "c.jpg"]);
    let second = album(dir.path(), "second", &["a.jpg"]);
    let mut state = open(&data, &first);
    let fault = inject(&session_file(&data, &state), Fault::Fails);

    assert!(state.trash_current().unwrap().success);
    assert!(state.trash_current().unwrap().success);
    assert_eq!(notices(&state), [storage::SAVE_FAILED]);
    assert_eq!(
        state.open_folder(second.clone()).unwrap_err(),
        storage::SAVE_FAILED
    );
    assert!(state.close_workspace().is_err());
    assert_eq!(state.undo_stack.len(), 2);
    assert_eq!(state.folder_path.as_deref(), Some(first.as_path()));

    drop(fault);
    state.open_folder(second).unwrap();
    drop(state);
    assert_eq!(open(&data, &first).undo_stack.len(), 2);
}

#[test]
fn a_session_from_a_newer_version_is_neither_opened_nor_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let first = album(dir.path(), "first", &["a.jpg", "b.jpg"]);
    let second = album(dir.path(), "second", &["a.jpg", "b.jpg"]);
    let state = open(&data, &first);
    let file = session_file(&data, &state);
    drop(state);
    let newer = r#"{"schema_version": 2, "undo_stack": "in another shape"}"#;
    fs::write(&file, newer).unwrap();

    let mut state = open(&data, &second);
    state.trash_current().unwrap();
    assert_eq!(
        state.open_folder(first).unwrap_err(),
        storage::NEWER_VERSION
    );
    assert_eq!(state.undo_stack.len(), 1);
    drop(state);
    assert_eq!(fs::read_to_string(&file).unwrap(), newer);
}

#[test]
fn a_registry_from_a_newer_version_is_not_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let album = album(dir.path(), "first", &["a.jpg"]);
    fs::create_dir(&data).unwrap();
    let newer = r#"{"schema_version": 2, "folders": {}}"#;
    fs::write(data.join("workspaces.json"), newer).unwrap();

    let mut state = AppState::new(data.clone());
    assert_eq!(notices(&state), [storage::NEWER_VERSION]);
    assert_eq!(
        state.open_folder(album).unwrap_err(),
        storage::NEWER_VERSION
    );
    assert_eq!(
        fs::read_to_string(data.join("workspaces.json")).unwrap(),
        newer
    );
}

#[test]
fn a_broken_registry_is_rebuilt_from_the_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let first = album(dir.path(), "first", &["a.jpg", "b.jpg"]);
    let mut state = open(&data, &first);
    state.trash_current().unwrap();
    let id = state.workspace_id.clone();
    drop(state);
    fs::write(data.join("workspaces.json"), "{ half").unwrap();

    let mut state = AppState::new(data.clone());
    assert_eq!(notices(&state), ["storage.registryCorrupt"]);
    assert!(data.join("workspaces.json.corrupt").is_file());
    state.open_folder(first).unwrap();
    assert_eq!(state.workspace_id, id);
    assert_eq!(state.undo_stack.len(), 1);
}

// --- The list ---------------------------------------------------------------

#[test]
fn removing_a_workspace_forgets_it_without_touching_the_album() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let first = album(dir.path(), "first", &["a.jpg", "b.jpg", "c.jpg"]);
    let mut state = open(&data, &first);
    state.trash_current().unwrap();
    state.skip(1).unwrap();
    let before = files(&first);
    let id = state.workspace_id.clone().unwrap();

    state.remove_workspace(&id, false).unwrap();
    assert!(state.folder_path.is_none());
    drop(state);
    std::thread::sleep(Duration::from_millis(400));

    assert_eq!(files(&first), before);
    let mut state = AppState::new(data.clone());
    assert!(state.storage.workspaces().unwrap().is_empty());
    assert_eq!(fs::read_dir(data.join("workspaces")).unwrap().count(), 0);
    assert_eq!(
        state.remove_workspace(&id, false).unwrap_err(),
        storage::UNKNOWN_WORKSPACE
    );
}

/// `remove_workspace` deletes a folder named after the identifier.
#[test]
fn an_identifier_cannot_name_another_folder() {
    for text in ["", "..", ".", "a/b", r"a\b", "C:", "a.b"] {
        assert!(WorkspaceId::parse(text).is_none(), "{text:?}");
        assert!(serde_json::from_value::<WorkspaceId>(text.into()).is_err());
    }
}

#[test]
fn a_folder_whose_files_are_all_processed_opens_as_finished() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let album = album(dir.path(), "first", &["a.jpg", "b.jpg"]);
    let mut state = open(&data, &album);
    state.rename_current("one").unwrap();
    state.rename_current("two").unwrap();
    drop(state);

    let mut state = open(&data, &album);
    assert!(state.to_frontend_state().session_complete);
    let summary = state.storage.workspaces().unwrap()[0].summary.clone();
    assert_eq!(summary.map(|s| (s.total, s.pending)), Some((2, 0)));
}

/// With "include subfolders" on, a disk that goes away looks like an album
/// without files.
#[test]
fn starting_over_without_the_disk_keeps_everything() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let first = album(dir.path(), "first", &["trip/a.jpg", "trip/b.jpg"]);
    let mut state = open(&data, &first);
    assert!(state.scan_recursive);
    state.trash_current().unwrap();
    let away = dir.path().join("away");
    fs::rename(&first, &away).unwrap();

    assert_eq!(state.restart_queue().unwrap_err(), storage::UNAVAILABLE);
    assert_eq!(state.items.len(), 1);
    assert_eq!(state.stats.trashed, 1);

    fs::rename(&away, &first).unwrap();
    state.undo_last().unwrap();
    assert!(first.join("trip/a.jpg").is_file());
}

#[test]
fn going_to_a_file_acts_on_that_file_and_keeps_the_order_of_the_queue() {
    let dir = tempfile::tempdir().unwrap();
    let album = album(dir.path(), "album", &["a.jpg", "b.jpg", "c.jpg", "d.jpg"]);
    let path = |name: &str| album.join(name).to_string_lossy().into_owned();
    let mut state = AppState::new(dir.path().join("data"));
    state.open_folder(album.clone()).unwrap();
    let ids = |state: &AppState| -> Vec<String> {
        let items = state.list_items().items;
        items.into_iter().map(|item| item.id).collect()
    };
    let order = ids(&state);

    assert!(state.go_to(&path("c.jpg")));
    assert_eq!(ids(&state), order);
    state.trash_current().unwrap();
    assert!(!album.join("c.jpg").exists());

    // The window may not know yet that it is gone. Nothing else is touched.
    let current = state.current_item().unwrap().id.clone();
    assert!(!state.go_to(&path("c.jpg")));
    assert_eq!(state.current_item().unwrap().id, current);

    assert!(state.go_to(&path("a.jpg")));
    state.rename_current("beach").unwrap();
    assert_eq!(state.list_items().processed, [path("beach.jpg")]);
    // What is done can be looked at again.
    assert!(state.go_to(&path("beach.jpg")));
    assert_eq!(state.current_item().unwrap().file_name, "beach.jpg");
}

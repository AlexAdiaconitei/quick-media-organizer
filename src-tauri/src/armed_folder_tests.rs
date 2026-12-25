//! The armed folder lasts until the user disarms it or arms another one.

use crate::state::AppState;
use std::fs;
use std::path::Path;

const FOLDER: &str = "trips/portugal";

/// An open album of `count` photos, saving into [`FOLDER`].
fn armed_album(dir: &Path, count: usize) -> AppState {
    let album = dir.join("album");
    fs::create_dir_all(&album).unwrap();
    for index in 1..=count {
        fs::write(album.join(format!("{index}.jpg")), b"photo").unwrap();
    }
    let mut state = AppState::new(dir.join("data"));
    state.open_folder(album).unwrap();
    state.set_armed_folder(Some(FOLDER.into())).unwrap();
    state
}

fn armed(state: &AppState) -> Option<&str> {
    state.armed_folder.as_deref()
}

#[test]
fn one_armed_folder_takes_a_run_of_files() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = armed_album(dir.path(), 3);

    for name in ["beach", "harbour"] {
        assert!(state.rename_current(name).unwrap().success);
        assert_eq!(armed(&state), Some(FOLDER));
    }

    let saved = fs::read_dir(dir.path().join("album").join(FOLDER)).unwrap();
    assert_eq!(saved.count(), 2);
}

#[test]
fn it_survives_skipping_in_both_directions_and_past_the_end() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = armed_album(dir.path(), 2);

    for delta in [1, -1, 1, 1] {
        state.skip(delta).unwrap();
        assert_eq!(armed(&state), Some(FOLDER), "after skipping {delta}");
    }
    assert!(state.to_frontend_state().session_complete);
}

#[test]
fn it_survives_deleting_undoing_and_starting_over() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = armed_album(dir.path(), 3);

    state.trash_current().unwrap();
    assert_eq!(armed(&state), Some(FOLDER), "after deleting");
    state.rename_current("beach").unwrap();
    state.undo_last().unwrap();
    assert_eq!(armed(&state), Some(FOLDER), "after undoing");
    state.restart_queue().unwrap();
    assert_eq!(armed(&state), Some(FOLDER), "after starting over");
}

#[test]
fn it_ends_when_disarmed_or_when_another_folder_is_armed() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = armed_album(dir.path(), 2);

    state.set_armed_folder(Some("gym".into())).unwrap();
    assert_eq!(armed(&state), Some("gym"));

    state.set_armed_folder(None).unwrap();
    state.rename_current("beach").unwrap();
    assert_eq!(armed(&state), None);
    assert!(!dir.path().join("album").join("gym").exists());
}

#[test]
fn it_survives_closing_and_reopening_the_album_and_the_app() {
    let dir = tempfile::tempdir().unwrap();
    let album = dir.path().join("album");
    let mut state = armed_album(dir.path(), 2);

    state.close_workspace().unwrap();
    assert_eq!(armed(&state), None);
    state.open_folder(album.clone()).unwrap();
    assert_eq!(armed(&state), Some(FOLDER), "after reopening the album");

    state.skip(1).unwrap();
    drop(state);
    let mut state = AppState::new(dir.path().join("data"));
    state.open_folder(album).unwrap();
    assert_eq!(armed(&state), Some(FOLDER), "after restarting the app");
}

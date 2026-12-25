//! Driven the way the commands do: opening albums, undoing and asking for what
//! is stored.

use super::overview::{self, Overview};
use super::{folder_in, stamp};
use crate::cut::{CutReport, PreparedCut, TrimNote};
use crate::preview::VideoPreviews;
use crate::state::AppState;
use filetime::FileTime;
use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

struct Fixture {
    dir: tempfile::TempDir,
    album: PathBuf,
}

impl Fixture {
    fn new(videos: &[&str]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let album = dir.path().join("album");
        fs::create_dir_all(&album).unwrap();
        for video in videos {
            fs::create_dir_all(album.join(video).parent().unwrap()).unwrap();
            fs::write(album.join(video), format!("original {video}")).unwrap();
        }
        Self { dir, album }
    }

    fn data(&self) -> PathBuf {
        self.dir.path().join("data")
    }

    fn open(&self) -> AppState {
        let mut state = AppState::new(self.data());
        state.open_folder(self.album.clone()).unwrap();
        state
    }

    fn write(&self, name: &str, content: &str) -> PathBuf {
        let path = self.album.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        path
    }

    /// Every file of the album and what it says.
    fn files(&self) -> BTreeMap<String, String> {
        walkdir::WalkDir::new(&self.album)
            .into_iter()
            .map(Result::unwrap)
            .filter(|entry| entry.file_type().is_file())
            .map(|entry| {
                let name = entry.path().strip_prefix(&self.album).unwrap();
                let name = name.to_string_lossy().replace('\\', "/");
                (name, fs::read_to_string(entry.path()).unwrap())
            })
            .collect()
    }

    fn app_folder(&self) -> PathBuf {
        self.album.join(".quick-media-organizer")
    }

    /// Replaces a video and dies before the app takes note of it.
    fn replace(&self, video: &str) -> CutReport {
        self.replace_as(video, "mp4", &folder_in(&self.album))
    }

    fn replace_as(&self, video: &str, extension: &str, backups: &Path) -> CutReport {
        let source = self.album.join(video);
        PreparedCut::replacing(&source, b"trimmed", extension, backups)
            .publish()
            .unwrap()
    }

    /// Leaves a checkpoint of a job that uses `path`.
    fn leave_job(&self, folder: &str, path: &Path) -> PathBuf {
        let folder = self.data().join(folder);
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("active.json");
        fs::write(&file, json!({ "plans": [{ "input": path }] }).to_string()).unwrap();
        file
    }
}

fn trim(state: &mut AppState, fixture: &Fixture, video: &str) -> PathBuf {
    let report = fixture.replace(video);
    let source = fixture.album.join(video).to_string_lossy().to_string();
    state.record_trim(&report, vec![source], 0).unwrap();
    report.backup.unwrap()
}

fn see(state: AppState, fixture: &Fixture) -> (Overview, AppState) {
    let state = Mutex::new(state);
    let overview = overview::read(&state, &fixture.dir.path().join("cache")).unwrap();
    (overview, state.into_inner().unwrap())
}

fn orphans(overview: &Overview) -> Vec<PathBuf> {
    let files = overview.albums.iter().flat_map(|album| &album.orphans);
    files.map(|file| PathBuf::from(&file.path)).collect()
}

fn make_old(path: &Path) {
    filetime::set_file_mtime(path, FileTime::from_unix_time(1_700_000_000, 0)).unwrap();
}

fn notice_keys(state: &AppState) -> Vec<String> {
    let notices = state.storage.notices.take();
    notices.into_iter().map(|notice| notice.key).collect()
}

// --- Backups that no history needs -------------------------------------------

/// H8: the history keeps 100 actions, and the backups of the rest stayed in the
/// album forever, with nothing in the app to say so.
#[test]
fn a_backup_is_only_deletable_once_its_action_leaves_the_history() {
    let fixture = Fixture::new(&["a.mp4", "b.mp4"]);
    let mut state = fixture.open();
    let first = trim(&mut state, &fixture, "a.mp4");
    let second = trim(&mut state, &fixture, "b.mp4");

    let (overview, mut state) = see(state, &fixture);
    assert_eq!(orphans(&overview), Vec::<PathBuf>::new());
    assert_eq!(overview.albums[0].needed_count, 2);

    // The oldest one makes room for other actions.
    let filler = state.undo_stack[1].clone();
    state.undo_stack.remove(0);
    state.undo_stack.push(filler);
    state.save();
    let (overview, mut state) = see(state, &fixture);
    assert_eq!(orphans(&overview), std::slice::from_ref(&first));
    assert_eq!(
        overview.albums[0].orphans[0].bytes,
        "original a.mp4".len() as u64
    );

    let freed = overview::delete_orphans(&mut state, &[first.clone(), second.clone()]).unwrap();
    assert_eq!((freed.count, freed.kept), (1, 1));
    assert!(!first.exists());
    assert_eq!(fs::read_to_string(&second).unwrap(), "original b.mp4");
}

/// Whoever asks, and wherever the history that mentions it is.
#[test]
fn a_backup_mentioned_by_any_history_is_never_deleted() {
    type Leave = fn(&Fixture, AppState) -> AppState;
    let another_album = |fixture: &Fixture| {
        let other = fixture.dir.path().join("other");
        fs::create_dir_all(&other).unwrap();
        other
    };
    let cases: [(&str, Leave); 5] = [
        ("open", |_, state| state),
        ("closed", |_, mut state| {
            state.close_workspace().unwrap();
            state
        }),
        ("damaged", |fixture, mut state| {
            let id = state.workspace_id.clone().unwrap();
            state.close_workspace().unwrap();
            let folder = fixture.data().join("workspaces").join(id.as_str());
            let session = fs::read_to_string(folder.join("session.json")).unwrap();
            fs::write(folder.join("session.json"), &session[..session.len() - 2]).unwrap();
            state
        }),
        ("of a newer version", |fixture, mut state| {
            let id = state.workspace_id.clone().unwrap();
            state.close_workspace().unwrap();
            let folder = fixture.data().join("workspaces").join(id.as_str());
            let session = fs::read_to_string(folder.join("session.json")).unwrap();
            let session = session.replace("\"schema_version\": 1", "\"schema_version\": 99");
            fs::write(folder.join("session.json"), session).unwrap();
            state
        }),
        ("still in the album, not imported", |fixture, mut state| {
            let id = state.workspace_id.clone().unwrap();
            state.close_workspace().unwrap();
            let file = fixture.data().join("workspaces").join(id.as_str());
            let session = fs::read(file.join("session.json")).unwrap();
            state.remove_workspace(&id, true).unwrap();
            fs::write(fixture.app_folder().join("session.json"), session).unwrap();
            state
        }),
    ];
    for (name, leave) in cases {
        let fixture = Fixture::new(&["vídeo.mp4"]);
        let mut state = fixture.open();
        let backup = trim(&mut state, &fixture, "vídeo.mp4");
        let mut state = leave(&fixture, state);
        if state.workspace_id.is_none() {
            state.open_folder(another_album(&fixture)).unwrap();
        }

        let freed = overview::delete_orphans(&mut state, std::slice::from_ref(&backup)).unwrap();

        assert_eq!((freed.count, freed.kept), (0, 1), "{name}");
        assert_eq!(fs::read_to_string(&backup).unwrap(), "original vídeo.mp4");
    }
}

#[test]
fn nothing_is_deleted_while_a_history_cannot_be_read() {
    let fixture = Fixture::new(&["a.mp4"]);
    let mut state = fixture.open();
    let backup = trim(&mut state, &fixture, "a.mp4");
    state.undo_stack.clear();
    state.save();
    // A job whose checkpoint is damaged can be of any album.
    let checkpoint = fixture.leave_job("jobs", &fixture.album);
    fs::write(&checkpoint, "{").unwrap();
    assert!(overview::delete_orphans(&mut state, std::slice::from_ref(&backup)).is_err());

    // The newest backups of a job are not in its checkpoint.
    fixture.leave_job("jobs", &fixture.album.join("b.mp4"));
    let freed = overview::delete_orphans(&mut state, std::slice::from_ref(&backup)).unwrap();
    assert_eq!(freed.kept, 1);

    fs::remove_file(checkpoint).unwrap();
    let freed = overview::delete_orphans(&mut state, std::slice::from_ref(&backup)).unwrap();
    assert_eq!(freed.count, 1);
}

#[test]
fn only_backups_of_the_app_can_be_deleted() {
    let fixture = Fixture::new(&["a.mp4", "clip_20260829_101500.mp4"]);
    let mut state = fixture.open();
    let not_ours = [
        fixture.album.join("clip_20260829_101500.mp4"),
        fixture.write(".quick-media-organizer/clip_20260829_101500.mp4", "x"),
        fixture.write(".quick-media-organizer/backups/holidays.mp4", "x"),
        fixture.write("backups/clip_20260829_101500.mp4", "x"),
    ];
    let freed = overview::delete_orphans(&mut state, &not_ours).unwrap();
    assert_eq!((freed.count, freed.kept), (0, 4));
    assert!(not_ours.iter().all(|path| path.is_file()));
}

/// Its history goes with it.
#[test]
fn removing_an_album_from_the_list_leaves_its_backups_as_orphans() {
    let fixture = Fixture::new(&["a.mp4"]);
    let mut state = fixture.open();
    let backup = trim(&mut state, &fixture, "a.mp4");
    let id = state.workspace_id.clone().unwrap();
    state.remove_workspace(&id, false).unwrap();
    assert!(backup.is_file());

    state.open_folder(fixture.album.clone()).unwrap();
    let (overview, _) = see(state, &fixture);
    assert_eq!(orphans(&overview), [backup]);
}

#[test]
fn the_app_folder_is_hidden_and_goes_away_when_it_is_empty() {
    let fixture = Fixture::new(&["a.mp4"]);
    let mut state = fixture.open();
    trim(&mut state, &fixture, "a.mp4");
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        let attributes = fs::metadata(fixture.app_folder())
            .unwrap()
            .file_attributes();
        assert_eq!(attributes & 2, 2);
    }
    state.undo_last().unwrap();
    assert!(!fixture.app_folder().exists());

    let backup = trim(&mut state, &fixture, "a.mp4");
    state.undo_stack.clear();
    state.save();
    overview::delete_orphans(&mut state, &[backup]).unwrap();
    assert!(!fixture.app_folder().exists());
}

// --- Replacements that were cut short ----------------------------------------

/// The app dies between both renames: the album has neither video.
fn die_between_renames(fixture: &Fixture, keeps_result: bool) -> PathBuf {
    let report = fixture.replace("a.mp4");
    let backup = report.backup.unwrap();
    let note = TrimNote::read(&TrimNote::path_for(&backup)).unwrap();
    let temporary = note.path_of(backup.parent().unwrap(), &note.temporary);
    fs::rename(&report.outputs[0], &temporary).unwrap();
    if !keeps_result {
        fs::remove_file(&temporary).unwrap();
    }
    assert!(!fixture.album.join("a.mp4").exists());
    backup
}

#[test]
fn closing_halfway_through_a_replacement_loses_nothing() {
    // The result was lost: the original returns to its place.
    let fixture = Fixture::new(&["a.mp4"]);
    drop(fixture.open());
    die_between_renames(&fixture, false);
    let state = fixture.open();
    assert_eq!(notice_keys(&state), ["storage.trimReturned"]);
    assert_eq!(state.items.len(), 1);
    assert_eq!(
        fixture.files(),
        BTreeMap::from([("a.mp4".into(), "original a.mp4".into())])
    );
    assert!(!fixture.app_folder().exists());

    // The result is good: the trim is completed and can be undone.
    let fixture = Fixture::new(&["a.mp4"]);
    drop(fixture.open());
    die_between_renames(&fixture, true);
    let mut state = fixture.open();
    assert_eq!(notice_keys(&state), ["storage.trimFinished"]);
    assert_eq!(state.items.len(), 1);
    assert_eq!(fixture.files()["a.mp4"], "trimmed");
    assert!(state.undo_last().unwrap().success);
    assert_eq!(
        fixture.files(),
        BTreeMap::from([("a.mp4".into(), "original a.mp4".into())])
    );
}

#[test]
fn a_trim_that_was_not_recorded_can_be_undone_after_opening_again() {
    let fixture = Fixture::new(&["a.mts"]);
    drop(fixture.open());
    fixture.replace_as("a.mts", "mp4", &folder_in(&fixture.album));
    assert_eq!(fixture.open().undo_stack.len(), 1);
    // The note is gone, so it is not recorded twice.
    let mut state = fixture.open();
    assert_eq!(state.undo_stack.len(), 1);
    assert!(state.undo_last().unwrap().success);
    assert_eq!(
        fixture.files(),
        BTreeMap::from([("a.mts".into(), "original a.mts".into())])
    );
}

/// Where a rename is a link and a removal, both names can be left.
#[test]
fn a_second_link_is_deleted_and_the_file_stays() {
    let fixture = Fixture::new(&["a.mp4"]);
    drop(fixture.open());
    let backup = die_between_renames(&fixture, true);
    fs::hard_link(&backup, fixture.album.join("a.mp4")).unwrap();
    let state = fixture.open();
    assert!(state.undo_stack.is_empty());
    assert_eq!(
        fixture.files(),
        BTreeMap::from([("a.mp4".into(), "original a.mp4".into())])
    );
}

#[test]
fn an_unclear_replacement_is_left_as_it_is() {
    let fixture = Fixture::new(&["a.mp4"]);
    drop(fixture.open());
    die_between_renames(&fixture, true);
    fixture.write("a.mp4", "another video");
    for path in fixture.files().keys() {
        if path.contains(".trim-tmp-") {
            // Old enough to look abandoned, but the note still names it.
            fs::write(fixture.album.join(path), "changed").unwrap();
            make_old(&fixture.album.join(path));
        }
    }
    let before = fixture.files();
    let state = fixture.open();
    assert_eq!(notice_keys(&state), ["storage.trimUnclear"]);
    assert_eq!(fixture.files(), before);
}

#[test]
fn a_replacement_of_a_live_job_is_left_to_it() {
    let fixture = Fixture::new(&["a.mp4"]);
    drop(fixture.open());
    die_between_renames(&fixture, true);
    fixture.write(
        ".qmo-replacing-20260829_101500_123456789-b.mp4",
        "original b",
    );
    make_old(&fixture.write(".qmo-tmp-0.mp4", "half"));
    fixture.leave_job("jobs", &fixture.album.join("a.mp4"));
    let before = fixture.files();
    let state = fixture.open();
    assert_eq!(fixture.files(), before);
    assert_eq!(notice_keys(&state), Vec::<String>::new());
}

// --- Files without a name ----------------------------------------------------

#[test]
fn an_original_left_without_its_name_is_offered_and_never_deleted() {
    let fixture = Fixture::new(&["b.mp4"]);
    let names = [
        ".qmo-replacing-20260829_101500_123456789-a.mp4",
        ".qmo-replacing-20260829_101500_123456789-b.mp4",
        ".qmo-undo-20260829_101500_123456789-c.mp4",
    ];
    for name in names {
        make_old(&fixture.write(name, name));
    }
    let state = fixture.open();
    assert_eq!(notice_keys(&state), ["storage.originalsFound"]);
    assert_eq!(state.items.len(), 1, "they are not media to review");
    assert_eq!(fixture.files().len(), 4);

    let (overview, mut state) = see(state, &fixture);
    let offered = &overview.albums[0].interrupted;
    let paths: Vec<PathBuf> = offered
        .iter()
        .map(|file| file.path.clone().into())
        .collect();
    assert_eq!(super::recovery::give_back(&mut state, &paths).unwrap(), 3);
    assert_eq!(state.items.len(), 4);
    let files = fixture.files();
    assert_eq!(files["a.mp4"], names[0]);
    assert_eq!(files["b.mp4"], "original b.mp4");
    assert_eq!(files["b (2).mp4"], names[1]);
    assert_eq!(files["c.mp4"], names[2]);
}

#[test]
fn abandoned_temporaries_are_deleted_and_the_rest_stay() {
    let fixture = Fixture::new(&["a.mp4"]);
    let mine = format!(".trim-tmp-20260829101500-{}-0-0.mp4", std::process::id());
    let abandoned = [
        ".trim-tmp-20260829101500-0-0-0.mp4",
        "trips/.qmo-tmp-3.jpg",
        ".qmo-tmp-move-0-1-a.jpg",
    ];
    let not_proven = [mine.as_str(), ".trim-tmp-notes.mp4"];
    for name in abandoned.iter().chain(&not_proven) {
        make_old(&fixture.write(name, "half"));
    }
    fixture.write(".qmo-tmp-4.jpg", "being written");
    fixture.open();
    let files = fixture.files();
    let left: Vec<&str> = files.keys().map(String::as_str).collect();
    let mut expected = vec!["a.mp4", ".qmo-tmp-4.jpg"];
    expected.extend(not_proven);
    expected.sort_unstable();
    assert_eq!(left, expected);
}

// --- The folders of older versions -------------------------------------------

#[test]
fn old_backup_folders_are_joined_without_losing_any_undo() {
    let fixture = Fixture::new(&["a.mp4", "b.mp4"]);
    let mut state = fixture.open();
    for (video, old) in [("a.mp4", "trim-backups"), ("b.mp4", "batch-backups")] {
        let report = fixture.replace_as(video, "mp4", &fixture.app_folder().join(old));
        let source = fixture.album.join(video).to_string_lossy().to_string();
        state.record_trim(&report, vec![source], 0).unwrap();
    }
    let id = state.workspace_id.clone().unwrap();
    drop(state);
    let session = fixture.data().join("workspaces").join(id.as_str());
    let before = fs::read(session.join("session.json")).unwrap();

    drop(fixture.open());
    assert_eq!(fs::read_dir(folder_in(&fixture.album)).unwrap().count(), 2);
    assert_eq!(fs::read_dir(fixture.app_folder()).unwrap().count(), 1);

    // As if the app had died before saving where they are now.
    fs::write(session.join("session.json"), before).unwrap();
    let state = fixture.open();
    let (overview, mut state) = see(state, &fixture);
    assert_eq!(orphans(&overview), Vec::<PathBuf>::new());
    assert!(state.undo_last().unwrap().success);
    assert!(state.undo_last().unwrap().success);
    let files = fixture.files();
    assert_eq!(files["a.mp4"], "original a.mp4");
    assert_eq!(files["b.mp4"], "original b.mp4");
    assert_eq!(files.len(), 2);
}

// --- Attempts to lose a backup or an undo ------------------------------------

fn record_at(state: &mut AppState, f: &Fixture, video: &str, backups: &Path) -> PathBuf {
    let report = f.replace_as(video, "mp4", backups);
    let source = f.album.join(video).to_string_lossy().to_string();
    state.record_trim(&report, vec![source], 0).unwrap();
    report.backup.unwrap()
}

/// The same album is open in two computers.
#[test]
fn undoing_finds_the_backups_that_another_computer_moved() {
    let f = Fixture::new(&["a.mp4"]);
    let mut state = f.open();
    record_at(
        &mut state,
        &f,
        "a.mp4",
        &f.app_folder().join("trim-backups"),
    );
    let mut other = AppState::new(f.dir.path().join("other-data"));
    other.open_folder(f.album.clone()).unwrap();
    let result = state.undo_last().unwrap();
    assert!(
        result.success,
        "{} left={}",
        result.message_key,
        state.undo_stack.len()
    );
}

/// A backup of a job whose checkpoint got damaged is offered for deletion.
#[test]
fn backups_of_a_job_with_a_damaged_checkpoint_are_kept() {
    let f = Fixture::new(&["a.mp4"]);
    let mut state = f.open();
    let backup = f.write(
        ".quick-media-organizer/backups/a_20260829_101500_123456789.mp4",
        "only copy",
    );
    let checkpoint = f.leave_job("jobs", &f.album.join("a.mp4"));
    let text = fs::read_to_string(&checkpoint).unwrap();
    fs::remove_file(&checkpoint).unwrap();
    fs::write(
        checkpoint.with_file_name("1.json.corrupt"),
        &text[..text.len() - 2],
    )
    .unwrap();
    let freed = overview::delete_orphans(&mut state, std::slice::from_ref(&backup)).unwrap();
    assert_eq!(freed.count, 0, "deleted the only copy");
}

/// The job was started when the album had another drive letter.
#[test]
fn a_job_protects_its_album_under_another_drive_letter() {
    let f = Fixture::new(&["a.mp4"]);
    let mut state = f.open();
    let id = state.workspace_id.clone().unwrap();
    let old = f.write(
        ".quick-media-organizer/batch-backups/a_20260829_101500_123456789.mp4",
        "only copy",
    );
    let folder = f.data().join("jobs");
    fs::create_dir_all(&folder).unwrap();
    fs::write(
        folder.join("1.json"),
        json!({
            "job": { "workspace_id": id, "workspace_root": "Q:\\album", "running": true },
            "plans": [{ "input": "Q:\\album\\a.mp4" }]
        })
        .to_string(),
    )
    .unwrap();
    let freed = overview::delete_orphans(&mut state, std::slice::from_ref(&old)).unwrap();
    assert_eq!(freed.count, 0, "deleted the backup of a live job");
    drop(state);
    f.open();
    assert!(old.is_file(), "moved under a live job");
}

/// Two videos replaced in the same second, by names without nanoseconds.
#[test]
fn backups_of_the_same_second_are_all_kept() {
    let f = Fixture::new(&["a.mp4"]);
    let mut state = f.open();
    let cited = f.write(
        ".quick-media-organizer/trim-backups/a_20260829_101500.mp4",
        "a",
    );
    let other = f.write(
        ".quick-media-organizer/batch-backups/b_20260829_101500.mp4",
        "b",
    );
    let twin = f.write(
        ".quick-media-organizer/batch-backups/a_20260829_101500.mp4",
        "a of the batch",
    );
    let folder = f.data().join("workspaces/x");
    fs::create_dir_all(&folder).unwrap();
    fs::write(
        folder.join("session.json"),
        json!({"undo": cited}).to_string(),
    )
    .unwrap();
    let freed = overview::delete_orphans(&mut state, &[cited.clone(), other, twin]).unwrap();
    assert_eq!(freed.count, 0);
}

/// The twin of a deleted backup takes its place in the history.
#[test]
fn two_backups_with_the_same_name_are_not_mixed() {
    let f = Fixture::new(&["a.mp4"]);
    let mut state = f.open();
    let backup = record_at(
        &mut state,
        &f,
        "a.mp4",
        &f.app_folder().join("batch-backups"),
    );
    let twin = folder_in(&f.album).join(backup.file_name().unwrap());
    fs::create_dir_all(twin.parent().unwrap()).unwrap();
    fs::write(&twin, "another trim").unwrap();
    // Both exist: nothing is overwritten and each keeps its content.
    drop(state);
    let mut state = f.open();
    assert_eq!(fs::read_to_string(&twin).unwrap(), "another trim");
    assert!(state.undo_last().unwrap().success);
    assert_eq!(f.files()["a.mp4"], "original a.mp4");
}

/// A damaged checkpoint anywhere stops the history from following its files.
#[test]
fn a_damaged_checkpoint_does_not_hide_moved_backups() {
    let f = Fixture::new(&["a.mp4"]);
    let mut state = f.open();
    record_at(
        &mut state,
        &f,
        "a.mp4",
        &f.app_folder().join("trim-backups"),
    );
    let id = state.workspace_id.clone().unwrap();
    let session = f
        .data()
        .join("workspaces")
        .join(id.as_str())
        .join("session.json");
    drop(state);
    let before = fs::read(&session).unwrap();
    drop(f.open());
    // Died before saving where they are now.
    fs::write(&session, before).unwrap();
    let checkpoint = f.leave_job("jobs", &f.album);
    fs::write(checkpoint, "{").unwrap();
    let mut state = f.open();
    let result = state.undo_last().unwrap();
    assert!(
        result.success,
        "{} left={}",
        result.message_key,
        state.undo_stack.len()
    );
}

/// Another album moves the backups that this history names.
#[test]
fn an_album_follows_the_backups_that_an_inner_one_moved() {
    let f = Fixture::new(&["inner/a.mp4"]);
    let mut state = f.open();
    state.scan_recursive = true;
    record_at(
        &mut state,
        &f,
        "inner/a.mp4",
        &f.album.join("inner/.quick-media-organizer/batch-backups"),
    );
    state.scan_recursive = false;
    state.save();
    state.open_folder(f.album.join("inner")).unwrap();
    state.open_folder(f.album.clone()).unwrap();
    assert_eq!(state.undo_stack.len(), 1);
    let result = state.undo_last().unwrap();
    assert!(
        result.success,
        "{} left={}",
        result.message_key,
        state.undo_stack.len()
    );
}

/// The history of 0.2.0 expired, but its untouched copy still names the backup.
#[test]
fn backups_of_an_imported_history_can_become_orphans() {
    let f = Fixture::new(&["a.mp4"]);
    let mut state = f.open();
    let backup = record_at(&mut state, &f, "a.mp4", &folder_in(&f.album));
    let id = state.workspace_id.clone().unwrap();
    state.close_workspace().unwrap();
    let session = fs::read(
        f.data()
            .join("workspaces")
            .join(id.as_str())
            .join("session.json"),
    )
    .unwrap();
    state.remove_workspace(&id, true).unwrap();
    drop(state);
    fs::write(f.app_folder().join("session.json"), session).unwrap();
    let mut state = f.open();
    assert_eq!(state.undo_stack.len(), 1);
    state.undo_stack.clear();
    state.save();
    let freed = overview::delete_orphans(&mut state, &[backup]).unwrap();
    assert_eq!(freed.count, 1, "never an orphan");
}

/// What is on screen, or being made for it, and nothing else.
#[test]
fn clearing_the_cache_leaves_what_is_in_use() {
    use crate::capabilities::{CapabilitySource, CapabilityStore, Detection, FfmpegIdentity};
    use std::sync::mpsc::{channel, Receiver, Sender};

    struct Slow(Mutex<(Sender<()>, Receiver<()>)>);
    impl CapabilitySource for Slow {
        fn identify(&self) -> Result<FfmpegIdentity, String> {
            let (started, release) = &*self.0.lock().unwrap();
            started.send(()).unwrap();
            release.recv().unwrap();
            Err("no ffmpeg".into())
        }
        fn detect(&self) -> Result<Detection, String> {
            unreachable!()
        }
    }

    let f = Fixture::new(&["a.mp4", "b.mp4"]);
    let cache = f.dir.path().join("cache");
    let previews = VideoPreviews::new(&cache, 5, Vec::new, |_, _| {});
    let add = |name: String| {
        let path = cache.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "12345").unwrap();
        path
    };
    let (light, strip) = {
        let key = crate::preview::key_for(&f.album.join("a.mp4")).unwrap();
        (
            add(format!("previews/{key}.light/3.mp4")),
            add(format!("filmstrips/{key}/3.jpg")),
        )
    };
    let other = add("previews/0123456789abcdef.light/3.mp4".into());
    let answers = add("capabilities.json".into());
    let (started, has_started) = channel();
    let (release, released) = channel();
    let slow = Slow(Mutex::new((started, released)));
    let capabilities = CapabilityStore::new(answers.clone(), Box::new(slow));

    let _ = previews.open("a".into(), &f.album.join("a.mp4"), true);
    std::thread::scope(|scope| {
        scope.spawn(|| capabilities.get());
        has_started.recv().unwrap();
        assert_eq!(overview::clear_cache(&cache, &previews, &capabilities), 5);
        assert!(light.is_file() && strip.is_file() && answers.is_file());
        assert!(!other.exists());
        release.send(()).unwrap();
    });

    previews.close_all();
    assert_eq!(overview::clear_cache(&cache, &previews, &capabilities), 15);
}

/// Cuts and clips that were not exported are work of the user.
#[test]
fn cuts_that_were_not_exported_are_counted_apart_and_kept() {
    let f = Fixture::new(&["a.mp4"]);
    let state = f.open();
    let id = state.workspace_id.clone().unwrap();
    let files = [
        f.data()
            .join("workspaces")
            .join(id.as_str())
            .join("edits/1.json"),
        f.data().join("edits/2.json"),
    ];
    for file in &files {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "{ \"cuts\": 1 }").unwrap();
    }
    let (overview, mut state) = see(state, &f);
    assert_eq!((overview.edits.count, overview.edits.bytes), (2, 26));
    assert!(overview.albums.is_empty());
    let total: u64 = walkdir::WalkDir::new(f.data())
        .into_iter()
        .map(|entry| entry.unwrap().metadata().unwrap())
        .filter(|metadata| metadata.is_file())
        .map(|metadata| metadata.len())
        .sum();
    assert_eq!(overview.data.bytes + overview.edits.bytes, total);
    overview::delete_orphans(&mut state, &files).unwrap();
    assert!(files.iter().all(|file| file.is_file()));
}

// --- The rest of what is stored ----------------------------------------------

#[test]
fn clearing_the_cache_only_deletes_what_the_app_put_there() {
    let fixture = Fixture::new(&["a.mp4"]);
    let cache = fixture.dir.path().join("cache");
    for file in [
        "previews/photos/a.jpg",
        "thumbnails/b.jpg",
        "EBWebView/state",
    ] {
        let path = cache.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "12345").unwrap();
    }
    let (overview, _) = see(fixture.open(), &fixture);
    assert_eq!(overview.cache.bytes, 10);
    assert!(overview.data.bytes > 0);
    let previews = VideoPreviews::new(&cache, 5, Vec::new, |_, _| {});
    let source = crate::capabilities::InstalledFfmpeg;
    let file = cache.join("capabilities.json");
    let capabilities = crate::capabilities::CapabilityStore::new(file, Box::new(source));
    assert_eq!(overview::clear_cache(&cache, &previews, &capabilities), 10);
    assert!(cache.join("EBWebView/state").is_file());
    let left = walkdir::WalkDir::new(&cache).into_iter();
    let left = left.filter(|entry| entry.as_ref().unwrap().file_type().is_file());
    assert_eq!(left.count(), 1);
}

#[test]
fn only_names_given_by_the_app_have_a_stamp() {
    let cases = [
        (
            "clip_20260829_101500_123456789.mp4",
            Some("20260829_101500_123456789"),
        ),
        ("a_b_20260829_101500.jpg", Some("20260829_101500")),
        ("clip.mp4", None),
        ("clip_1_2_3.mp4", None),
        ("clip_20260829_1015.mp4", None),
    ];
    for (name, expected) in cases {
        assert_eq!(stamp(name), expected, "{name}");
    }
}

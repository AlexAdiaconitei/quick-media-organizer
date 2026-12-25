//! Attempts to delete, from the window, what an undo or a job still needs.

use super::resume::{make_legacy, start_replacing, Killed};
use super::*;
use walkdir::WalkDir;

/// Where the backups are, and where the checkpoint, the note and the history
/// say that they are.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Folders {
    Current,
    /// As an older version left everything.
    Old,
    /// They were moved while the job was away: another computer opened the
    /// album, or the app died before writing it down.
    Moved,
}

fn all_files(folder: &Path) -> Vec<PathBuf> {
    WalkDir::new(folder)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file())
        .map(|entry| entry.path().to_path_buf())
        .collect()
}

fn go_back_in_time(killed: &Killed, folders: Folders, old_name: &str) {
    if folders == Folders::Current {
        return;
    }
    for file in all_files(&killed.data()) {
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        let current = r".quick-media-organizer\\backups";
        let old = format!(r".quick-media-organizer\\{old_name}");
        let text = text.replace(current, &old);
        let text = text.replace(
            ".quick-media-organizer/backups",
            &format!(".quick-media-organizer/{old_name}"),
        );
        fs::write(&file, text).unwrap();
    }
    let app_folder = killed.album().join(".quick-media-organizer");
    if folders == Folders::Old && app_folder.join("backups").exists() {
        fs::rename(app_folder.join("backups"), app_folder.join(old_name)).unwrap();
    }
}

/// Everything the storage section can do, to every file there is. What it
/// deletes cannot be named by any history or checkpoint.
fn try_to_delete_everything(bench: &Bench, killed: &Killed, is_over: bool, case: &str) {
    let album = killed.album();
    let before = all_files(&album);
    let read = |file: PathBuf| fs::read_to_string(file).ok();
    let written: Vec<String> = all_files(&killed.data())
        .into_iter()
        .filter_map(read)
        .collect();

    bench.ok("get_storage_overview", json!({}));
    let paths = json!({ "paths": before });
    let freed = bench.ok("delete_orphan_backups", paths.clone());
    assert!(is_over || freed["count"] == 0, "{case}: {freed}");
    for file in before.iter().filter(|file| !file.exists()) {
        let name = file.file_name().unwrap().to_str().unwrap();
        let is_named = written.iter().any(|text| text.contains(name));
        assert!(!is_named, "{case}: {name} was needed");
    }
    bench.ok("recover_originals", paths);
    bench.ok("clear_cache", json!({}));
}

fn attack(killed: &Killed, name: &str, case: &str) {
    let album = killed.album();
    let bench = Bench::open(&killed.data(), &album);
    try_to_delete_everything(&bench, killed, false, &format!("{case}, pending"));
    let status = bench.run_to_the_end(&killed.job);
    assert_eq!(status["items"][0]["state"], "done", "{case}: {status}");
    try_to_delete_everything(&bench, killed, false, &format!("{case}, not recorded"));
    bench.finalize(&killed.job);
    try_to_delete_everything(&bench, killed, true, &format!("{case}, recorded"));
    drop(bench);

    let bench = Bench::open(&killed.data(), &album);
    try_to_delete_everything(&bench, killed, true, &format!("{case}, opened again"));
    let undone = bench.ok("undo_last", json!({}));
    assert_eq!(undone["success"], true, "{case}: {undone}");
    let restored = fs::read_to_string(album.join(name)).unwrap();
    assert!(restored.starts_with("the original"), "{case}");
    assert!(
        !album.join(".quick-media-organizer").exists(),
        "{case}: {:?}",
        all_files(&album)
    );
}

/// The app is killed at every moment of a replacement, whose backups are where
/// this version or an older one keeps them.
#[test]
fn no_backup_that_an_undo_or_a_job_needs_can_be_deleted() {
    let every = [Folders::Current, Folders::Old, Folders::Moved];
    std::thread::scope(|scope| {
        for folders in every {
            for legacy in [false, true] {
                scope.spawn(move || {
                    let killed = Killed::new(&["a.png"], start_replacing(true));
                    for moment in 0..killed.moments {
                        killed.go_back_to(moment);
                        go_back_in_time(&killed, folders, "batch-backups");
                        if legacy {
                            make_legacy(&killed.data(), &killed.job);
                        }
                        let case = format!("photo {folders:?} {legacy} {moment}");
                        attack(&killed, "a.png", &case);
                    }
                });
            }
            scope.spawn(move || {
                let killed = Killed::new(&["a.mts"], |bench, files| {
                    bench.cut(&files[0], replace_with_cut())
                });
                for moment in 0..killed.moments {
                    killed.go_back_to(moment);
                    go_back_in_time(&killed, folders, "trim-backups");
                    attack(&killed, "a.mts", &format!("video {folders:?} {moment}"));
                }
            });
        }
    });
}

/// Neither is anything deleted while the jobs of the last run are not back.
#[test]
fn deleting_waits_for_the_jobs_to_be_back() {
    let dir = tempfile::tempdir().unwrap();
    let app = TestApp::unopened(
        &dir.path().join("data"),
        FakeFfmpeg::default(),
        EncoderSource::installed,
    );
    let args = json!({ "paths": [dir.path().join("a.jpg")] });
    let answer = app.send("delete_orphan_backups", args);
    assert!(answer.recv_timeout(Duration::from_millis(200)).is_err());
    app.app.state::<JobGate>().open();
    assert!(answer.recv_timeout(TIMEOUT).is_ok());
}

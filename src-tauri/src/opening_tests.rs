//! Opening an album: how much of the disk it looks at, and what happens when
//! the dates arrive after the first file is on screen.

use crate::details::{waits, AlbumDetails};
use crate::media::walks;
use crate::models::SortMode;
use crate::state::AppState;
use crate::workspaces::{self, relocate, Request};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

const LONG: Duration = Duration::from_secs(20);

/// A photo with `taken` (`2024:05:01 10:00:00`) in its EXIF.
fn write_photo(path: &Path, taken: &str) {
    let mut exif = b"II*\0\x08\0\0\0\x01\0\x69\x87\x04\0\x01\0\0\0\x1a\0\0\0\0\0\0\0".to_vec();
    exif.extend(b"\x01\0\x03\x90\x02\0\x14\0\0\0\x2c\0\0\0\0\0\0\0");
    exif.extend(taken.as_bytes());
    exif.push(0);
    let mut file = vec![0xFF, 0xD8, 0xFF, 0xE1];
    file.extend((exif.len() as u16 + 8).to_be_bytes());
    file.extend(b"Exif\0\0");
    file.extend(exif);
    file.extend([0xFF, 0xD9]);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, file).unwrap();
}

/// `names` in the order they were taken, copied in the order of `copied`.
fn album(root: &Path, names: &str, copied: &str) -> PathBuf {
    let album = root.join("album");
    for (day, name) in (1..).zip(names.chars()) {
        write_photo(
            &album.join(format!("{name}.jpg")),
            &format!("2020:01:{day:02} 10:00:00"),
        );
    }
    for (day, name) in (1..).zip(copied.chars()) {
        set_modified(&album.join(format!("{name}.jpg")), day);
    }
    album
}

fn set_modified(path: &Path, day: u64) {
    let time = std::time::UNIX_EPOCH + Duration::from_secs((20_000 + day) * 86_400);
    let file = fs::File::options().write(true).open(path).unwrap();
    file.set_modified(time).unwrap();
}

struct App {
    state: Arc<Mutex<AppState>>,
    ready: Receiver<()>,
    /// Locked, no dates arrive.
    gate: Arc<RwLock<()>>,
}

impl App {
    fn new(root: &Path) -> Self {
        let (told, ready) = channel();
        let details = AlbumDetails::new(&root.join("cache"), move || {
            let _ = told.send(());
        });
        let gate = Arc::clone(&details.gate);
        Self {
            gate,
            state: Arc::new(Mutex::new(AppState::with_details(
                root.join("data"),
                details,
            ))),
            ready,
        }
    }

    /// As the command does it, with the dates still on their way.
    fn open_slowly(&self, album: &Path) {
        let held = self.gate.write().unwrap();
        workspaces::open(&self.state, &Request::Path(album.to_path_buf())).unwrap();
        self.do_with(|state| drop(state.to_frontend_state()));
        drop(held);
    }

    fn open(&self, album: &Path) {
        self.do_with(|state| state.open_folder(album.to_path_buf()).unwrap());
    }

    fn do_with<T>(&self, work: impl FnOnce(&mut AppState) -> T) -> T {
        let mut state = self.state.lock().unwrap();
        let result = work(&mut state);
        state.to_frontend_state();
        result
    }

    fn settle(&self) {
        self.ready.recv_timeout(LONG).expect("the dates arrive");
        self.do_with(AppState::settle_queue);
    }

    /// The queue with the current file in capitals.
    fn queue(&self) -> String {
        self.do_with(|state| {
            let current = state.current_index;
            let names = state.items.iter().enumerate().map(|(index, item)| {
                let name = item.file_name.trim_end_matches(".jpg");
                if index == current {
                    name.to_uppercase()
                } else {
                    name.to_string()
                }
            });
            names.collect()
        })
    }
}

#[test]
fn opening_an_album_walks_it_once() {
    let dir = tempfile::tempdir().unwrap();
    let album = album(dir.path(), "ab", "ab");
    write_photo(&album.join("trip/day/c.jpg"), "2020:02:01 10:00:00");
    write_photo(&album.join("_deleted/d.jpg"), "2020:02:01 10:00:00");
    write_photo(
        &album.join(".quick-media-organizer/batch-backups/e.jpg"),
        "2020:02:01 10:00:00",
    );
    let app = App::new(dir.path());
    // The root, a, b, trip, day and c.
    let expected = (1, 6);

    for visit in ["first", "second"] {
        let (walks, entries, frontend) = walks::during(|| {
            workspaces::open(&app.state, &Request::Path(album.clone())).unwrap();
            app.state.lock().unwrap().to_frontend_state()
        });
        assert_eq!((walks, entries), expected, "{visit}");
        assert_eq!(frontend.total, 2);
        assert_eq!(frontend.existing_subfolders, ["trip", "trip/day"]);
    }

    app.do_with(|state| {
        let mode = (state.sort_mode, state.rename_mode);
        let (walks, _, _) = walks::during(|| {
            state.set_options(mode.0, true, mode.1).unwrap();
            state.to_frontend_state()
        });
        assert_eq!((walks, state.items.len()), (1, 3));
    });
    let (walks, entries, frontend) = walks::during(|| {
        workspaces::open(&app.state, &Request::Path(album.clone())).unwrap();
        app.state.lock().unwrap().to_frontend_state()
    });
    assert_eq!((walks, entries), expected, "with subfolders");
    assert_eq!(frontend.total, 3);

    let (walks, _, _) = walks::during(|| {
        // It wrote nothing in this album.
        let job = crate::batch::runner::new_job_status("job".into(), vec![], None, false);
        app.do_with(|state| assert!(state.record_batch(&job).unwrap()));
        app.do_with(|state| state.restart_queue().unwrap());
    });
    assert_eq!(walks, 1, "starting over");
}

#[test]
fn an_album_with_everything_in_subfolders_is_walked_once() {
    let dir = tempfile::tempdir().unwrap();
    let album = dir.path().join("album");
    write_photo(&album.join("trip/a.jpg"), "2020:02:01 10:00:00");
    let app = App::new(dir.path());
    let (walks, _, ()) = walks::during(|| app.open(&album));
    assert_eq!(walks, 1);
    app.do_with(|state| assert!(state.scan_recursive && state.items.len() == 1));
}

/// What 0.2.0 left inside the album, reviewed up to `current`.
fn write_old_session(album: &Path, current: &str, sort_mode: &str) {
    let path = |name: &str| album.join(name).to_string_lossy().to_string();
    let session = serde_json::json!({
        "folder_path": album,
        "current_index": 1,
        "current_item_paths": [path(current)],
        "sort_mode": sort_mode,
        "scan_recursive": false,
        "rename_mode": "free",
        "counter_map": {},
        "recent_folders": [],
        "armed_folder": null,
        "undo_stack": [{
            "type": "trash",
            "moves": [{ "from": path("_deleted/z.jpg"), "to": path("z.jpg") }],
            "focus_paths": [path("z.jpg")],
            "stat_kind": "trashed",
        }],
        "stats": { "renamed": 0, "trashed": 1, "moved": 0, "skipped": 0 },
        "processed_paths": [path("a.jpg"), path("z.jpg")],
    });
    let folder = album.join(".quick-media-organizer");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("session.json"), session.to_string()).unwrap();
}

#[test]
fn importing_a_session_from_0_2_0_walks_the_album_once_and_keeps_it() {
    let dir = tempfile::tempdir().unwrap();
    let album = album(dir.path(), "abcd", "dcba");
    write_photo(&album.join("_deleted/z.jpg"), "2020:01:01 09:00:00");
    write_old_session(&album, "b.jpg", "exif_date");
    let app = App::new(dir.path());

    let (walks, _, ()) = walks::during(|| {
        workspaces::open(&app.state, &Request::Path(album.clone())).unwrap();
        app.do_with(|_| ());
    });

    assert_eq!(walks, 1);
    assert_eq!(app.queue(), "aBcd");
    app.do_with(|state| {
        assert_eq!(state.stats.trashed, 1);
        state.undo_last().unwrap();
    });
    assert!(album.join("z.jpg").is_file());
}

#[test]
fn the_first_file_is_shown_before_the_dates_are_known() {
    let dir = tempfile::tempdir().unwrap();
    let album = album(dir.path(), "abcde", "caebd");
    let app = App::new(dir.path());

    app.open_slowly(&album);
    assert_eq!(app.queue(), "Caebd", "by the date they were copied");
    app.settle();
    assert_eq!(app.queue(), "Cabde");

    // It opens the same way again, now at once.
    app.do_with(|state| state.close_workspace().unwrap());
    let held = app.gate.write().unwrap();
    app.open(&album);
    drop(held);
    assert_eq!(app.queue(), "Cabde");
}

#[test]
fn everything_not_seen_yet_is_offered_after_the_dates_arrive() {
    let dir = tempfile::tempdir().unwrap();
    let album = album(dir.path(), "abcde", "ecadb");
    let app = App::new(dir.path());
    app.open_slowly(&album);
    app.do_with(|state| state.skip(1).unwrap());
    assert_eq!(app.queue(), "eCadb");
    app.settle();
    assert_eq!(app.queue(), "eCabd");

    let mut offered = String::new();
    while !app.do_with(|state| state.to_frontend_state().session_complete) {
        offered.extend(app.queue().chars().filter(char::is_ascii_uppercase));
        app.do_with(|state| state.skip(1).unwrap());
    }
    assert_eq!(offered, "CABD");
}

#[test]
fn what_was_done_meanwhile_survives_the_new_order() {
    let dir = tempfile::tempdir().unwrap();
    let album = album(dir.path(), "abcde", "ecadb");
    let app = App::new(dir.path());
    app.open_slowly(&album);
    app.do_with(|state| state.trash_current().unwrap());
    app.do_with(|state| state.rename_current("beach").unwrap());
    assert_eq!(app.queue(), "beachAdb");
    app.settle();
    assert_eq!(app.queue(), "beachAbd");

    app.do_with(|state| {
        assert_eq!((state.stats.trashed, state.stats.renamed), (1, 1));
        assert_eq!(state.undo_stack.len(), 2);
        state.undo_last().unwrap();
    });
    assert_eq!(app.queue(), "Cabd");
    app.do_with(|state| state.undo_last().unwrap());
    assert!(album.join("e.jpg").is_file());
    let mut left: Vec<char> = app.queue().to_lowercase().chars().collect();
    left.sort_unstable();
    assert_eq!(left, ['a', 'b', 'c', 'd', 'e']);
}

#[test]
fn reaching_the_end_too_soon_goes_on_with_what_is_left() {
    let dir = tempfile::tempdir().unwrap();
    let album = album(dir.path(), "abcd", "abdc");
    let app = App::new(dir.path());
    app.open(&album);
    app.do_with(|state| state.skip(1).unwrap());
    app.do_with(|state| state.close_workspace().unwrap());
    fs::remove_dir_all(dir.path().join("cache")).unwrap();

    // Resumed at b. Copied again: c is now before it, but was never seen.
    set_modified(&album.join("c.jpg"), 0);
    app.open_slowly(&album);
    assert_eq!(app.queue(), "caBd");
    app.do_with(|state| state.skip(1).unwrap());
    app.do_with(|state| state.skip(1).unwrap());
    assert!(app.do_with(|state| state.to_frontend_state().session_complete));
    app.settle();
    assert_eq!(app.queue(), "abdC");
    assert!(!app.do_with(|state| state.to_frontend_state().session_complete));
}

#[test]
fn a_session_closed_before_the_dates_arrived_goes_on_where_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let album = album(dir.path(), "abcde", "ecadb");
    let app = App::new(dir.path());
    let held = app.gate.write().unwrap();
    workspaces::open(&app.state, &Request::Path(album.clone())).unwrap();
    app.do_with(|state| state.skip(1).unwrap());
    app.do_with(|state| state.close_workspace().unwrap());
    drop(held);

    app.open(&album);
    assert_eq!(app.queue(), "eCabd");
}

#[test]
fn a_moved_album_opens_in_the_same_order() {
    let dir = tempfile::tempdir().unwrap();
    let album = album(dir.path(), "abcde", "ecadb");
    let app = App::new(dir.path());
    app.open_slowly(&album);
    app.do_with(|state| state.skip(1).unwrap());
    app.settle();
    let id = app.do_with(|state| state.workspace_id.clone().unwrap());

    let moved = dir.path().join("moved");
    fs::rename(&album, &moved).unwrap();
    let held = app.gate.write().unwrap();
    relocate(&app.state, &id, &moved, false).unwrap();
    drop(held);
    assert_eq!(app.queue(), "eCadb");
    app.settle();
    assert_eq!(app.queue(), "eCabd");
}

#[test]
fn dates_of_an_album_that_is_not_open_any_more_are_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let first = album(dir.path(), "abc", "cba");
    let second = dir.path().join("second");
    for (day, name) in (1..).zip(["x", "y"]) {
        write_photo(&second.join(format!("{name}.jpg")), "2020:01:01 10:00:00");
        set_modified(&second.join(format!("{name}.jpg")), day);
    }
    let app = App::new(dir.path());

    let held = app.gate.write().unwrap();
    workspaces::open(&app.state, &Request::Path(first.clone())).unwrap();
    workspaces::open(&app.state, &Request::Path(second)).unwrap();
    drop(held);
    app.settle();
    assert_eq!(app.queue(), "Xy");
    assert!(
        app.ready.recv_timeout(Duration::from_millis(300)).is_err(),
        "the first album still reports its dates"
    );

    let held = app.gate.write().unwrap();
    fs::remove_dir_all(dir.path().join("cache")).unwrap();
    workspaces::open(&app.state, &Request::Path(first)).unwrap();
    app.do_with(|state| state.close_workspace().unwrap());
    drop(held);
    app.do_with(AppState::settle_queue);
    assert_eq!(app.queue(), "");
}

#[test]
fn waiting_for_the_dates_does_not_hold_the_state() {
    // Whether the state was free each time that someone began to wait.
    let is_free_during = |act: &dyn Fn(&App, &Path)| {
        let dir = tempfile::tempdir().unwrap();
        let album = album(dir.path(), "abc", "cba");
        let app = App::new(dir.path());
        let (told, seen) = channel();
        let state = Arc::clone(&app.state);
        waits::during(
            move || told.send(state.try_lock().is_ok()).unwrap(),
            || act(&app, &album),
        );
        seen.try_iter().collect::<Vec<_>>()
    };

    let opening = |app: &App, album: &Path| {
        workspaces::open(&app.state, &Request::Path(album.to_path_buf())).unwrap();
    };
    assert_eq!(is_free_during(&opening), [true]);
    // This one does hold it, so it would be noticed.
    assert_eq!(is_free_during(&App::open), [false]);
}

/// Videos used to go by the date they were copied. This one goes by when it was
/// taken now, which is behind the photo the user had got to.
#[test]
fn an_old_session_still_offers_the_videos_that_change_place() {
    let Ok(ffmpeg) = crate::video::find_binary("ffmpeg") else {
        eprintln!("skipping: ffmpeg not installed");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let album = album(dir.path(), "abcd", "abcd");
    write_photo(&album.join("_deleted/z.jpg"), "2020:01:01 09:00:00");
    let video = album.join("v.mp4");
    let made = crate::video::no_window_command(&ffmpeg)
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=red:size=64x64:duration=1",
        ])
        .args(["-metadata", "creation_time=2020-01-02T00:00:00Z"])
        .arg(&video)
        .status()
        .unwrap();
    assert!(made.success());
    write_old_session(&album, "c.jpg", "exif_date");

    let app = App::new(dir.path());
    app.open_slowly(&album);
    app.settle();
    assert_eq!(app.queue(), "abCv.mp4d");
    app.do_with(|state| {
        assert_eq!(state.items[3].duration_ms, Some(1000));
        assert!(state.snapshot().unwrap().session.processed_paths.len() == 2);
        state.undo_last().unwrap();
    });
    assert!(album.join("z.jpg").is_file());

    app.do_with(|state| state.close_workspace().unwrap());
    app.open(&album);
    let queue = app.queue().to_lowercase();
    assert!(queue.find('v') > queue.find('c'), "{queue}");
}

#[test]
fn sorting_by_name_never_changes_place() {
    let dir = tempfile::tempdir().unwrap();
    let album = album(dir.path(), "dcba", "bdac");
    write_old_session(&album, "b.jpg", "file_name");
    let app = App::new(dir.path());
    app.open_slowly(&album);
    assert_eq!(app.queue(), "aBcd");
    app.settle();
    assert_eq!(app.queue(), "aBcd");
    app.do_with(|state| assert_eq!(state.sort_mode, SortMode::FileName));
}

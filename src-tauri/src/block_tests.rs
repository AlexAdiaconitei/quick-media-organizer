//! Many files at once: all of them or none, whatever happens in between.

use crate::block::names::{choose, Naming};
use crate::cut::Fingerprint;
use crate::fs_util::faults::{self, Fault};
use crate::fs_util::{copy_file_preserve, steps};
use crate::media::scan_folder;
use crate::models::{ActionResult, SortMode};
use crate::state::block::{BlockAction, BlockRequest};
use crate::state::AppState;
use crate::storage::json::faults as writing;
use filetime::FileTime;
use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use walkdir::WalkDir;

const DATE: i64 = 1_700_000_000;

/// What identifies a file: its content and its date.
type Files = BTreeMap<String, (String, i64)>;

/// Everything there is in the album, folders too, by its path. Our own
/// folder does not count.
fn files(album: &Path) -> Files {
    WalkDir::new(album)
        .min_depth(1)
        .into_iter()
        .map(Result::unwrap)
        .map(|entry| {
            let name = entry.path().strip_prefix(album).unwrap();
            let name = name.to_string_lossy().replace('\\', "/");
            if entry.file_type().is_dir() {
                return (format!("{name}/"), (String::new(), 0));
            }
            let date = FileTime::from_last_modification_time(&entry.metadata().unwrap());
            let content = fs::read_to_string(entry.path()).unwrap();
            (name, (content, date.unix_seconds()))
        })
        .collect()
}

/// By path only.
fn names(album: &Path) -> Vec<String> {
    let files = files(album).into_keys();
    files.filter(|name| !name.ends_with('/')).collect()
}

struct Bench {
    dir: tempfile::TempDir,
    album: PathBuf,
}

impl Bench {
    fn new(files: &[&str]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let album = dir.path().join("world").join("album");
        fs::create_dir_all(&album).unwrap();
        let bench = Self { dir, album };
        for (index, file) in files.iter().enumerate() {
            bench.write(file, &format!("content of {file}"), DATE + index as i64);
        }
        bench
    }

    /// `photo_000.jpg`...
    fn with_photos(count: usize) -> Self {
        let names: Vec<String> = (0..count).map(|n| format!("photo_{n:03}.jpg")).collect();
        Self::new(&names.iter().map(String::as_str).collect::<Vec<_>>())
    }

    fn write(&self, file: &str, content: &str, date: i64) {
        let path = self.album.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        filetime::set_file_mtime(&path, FileTime::from_unix_time(date, 0)).unwrap();
    }

    fn world(&self) -> PathBuf {
        self.dir.path().join("world")
    }

    fn data(&self) -> PathBuf {
        self.world().join("data")
    }

    fn open(&self) -> AppState {
        open(&self.world())
    }

    fn id(&self, file: &str) -> String {
        let path = file
            .split('/')
            .fold(self.album.clone(), |path, part| path.join(part));
        path.to_string_lossy().into_owned()
    }

    fn note(&self) -> bool {
        has_note(&self.data())
    }
}

fn open(world: &Path) -> AppState {
    let mut state = AppState::new(world.join("data"));
    state.open_folder(world.join("album")).unwrap();
    state
}

fn has_note(data: &Path) -> bool {
    WalkDir::new(data)
        .into_iter()
        .filter_map(Result::ok)
        .any(|entry| entry.file_name() == "block.json")
}

fn to_folder(folder: &str) -> BlockAction {
    BlockAction::Move {
        folder: folder.into(),
    }
}

fn to_name(base: &str) -> BlockAction {
    BlockAction::Rename {
        base: base.into(),
        start: 1,
    }
}

fn request(state: &AppState, action: BlockAction) -> BlockRequest {
    let files = state.items.iter().map(|item| item.id.clone()).collect();
    BlockRequest { files, action }
}

/// To every file of the queue.
fn run(state: &mut AppState, action: BlockAction) -> ActionResult {
    let request = request(state, action);
    state.run_block(&request, None, &|_| true).unwrap()
}

fn ids(state: &AppState) -> Vec<String> {
    state
        .items
        .iter()
        .map(|item| item.file_name.clone())
        .collect()
}

fn notices(state: &AppState) -> Vec<String> {
    let notices = state.storage.notices.take();
    notices.into_iter().map(|notice| notice.key).collect()
}

const ACTIONS: [fn() -> BlockAction; 3] = [
    || to_folder("trips/2024"),
    || BlockAction::Trash,
    || to_name("beach"),
];

// --- Acceptance -------------------------------------------------------------

#[test]
fn two_hundred_files_are_back_as_they_were_after_undoing() {
    for action in ACTIONS {
        let bench = Bench::with_photos(200);
        let before = files(&bench.album);
        let mut state = bench.open();

        let result = run(&mut state, action());
        assert!(result.success, "{}", result.message_key);
        assert_eq!(result.message_args["count"], "200");
        let after = files(&bench.album);
        assert!(before.keys().all(|name| !after.contains_key(name)));
        assert_eq!(state.undo_stack.len(), 1);

        assert!(state.undo_last().unwrap().success);
        assert_eq!(files(&bench.album), before);
        assert!(state.undo_stack.is_empty());
        assert_eq!(ids(&state).len(), 200);
        assert!(!bench.note());
    }
}

#[test]
fn a_failure_at_the_fiftieth_file_leaves_everything_as_it_was() {
    for action in ACTIONS {
        let bench = Bench::with_photos(200);
        let mut state = bench.open();
        let (before, queue) = (files(&bench.album), ids(&state));
        let request = request(&state, action());
        let target = state.preview_block(&request).unwrap().names[49].to.clone();
        let folder = match request.action {
            BlockAction::Move { .. } => "trips/2024",
            BlockAction::Trash => "_deleted",
            BlockAction::Rename { .. } => ".",
        };
        let stranger = bench.album.join(folder).join(target);

        // Another program leaves a file there when 49 are done.
        let result = state.run_block(&request, None, &|step| {
            if step.done == 49 {
                fs::write(&stranger, "stranger").unwrap();
            }
            true
        });
        let result = result.unwrap();
        assert!(!result.success);
        assert_eq!(result.message_key, "bulk.taken");
        assert_eq!(fs::read_to_string(&stranger).unwrap(), "stranger");
        fs::remove_file(&stranger).unwrap();
        for folder in ["trips/2024", "trips", "_deleted"] {
            // They could not go with the stranger inside.
            let _ = fs::remove_dir(bench.album.join(folder));
        }
        assert_eq!(files(&bench.album), before);
        assert_eq!(ids(&state), queue);
        assert!(state.undo_stack.is_empty() && !bench.note());
        assert_eq!(
            state.stats.moved + state.stats.trashed + state.stats.renamed,
            0
        );
        // And it can be done afterwards.
        assert!(run(&mut state, action()).success);
    }
}

// --- Being killed -----------------------------------------------------------

fn copy_tree(from: &Path, to: &Path) {
    for entry in WalkDir::new(from).into_iter().filter_map(Result::ok) {
        let place = to.join(entry.path().strip_prefix(from).unwrap());
        if entry.file_type().is_dir() {
            fs::create_dir_all(&place).unwrap();
        } else {
            copy_file_preserve(entry.path(), &place).unwrap();
        }
    }
}

/// Runs `act` on `world` and returns how the disk was after each change.
fn record(world: &Path, shots: &Path, act: impl FnOnce()) -> Vec<PathBuf> {
    let taken = Arc::new(Mutex::new(Vec::new()));
    let (from, to, list) = (world.to_owned(), shots.to_owned(), Arc::clone(&taken));
    let watch = steps::watch(world, move || {
        let mut list = list.lock().unwrap();
        let shot = to.join(list.len().to_string());
        copy_tree(&from, &shot);
        list.push(shot);
    });
    act();
    drop(watch);
    let taken = taken.lock().unwrap().clone();
    assert!(taken.len() > 3, "nothing was seen");
    taken
}

/// The session keeps the place of the album, which here is another one.
fn relocate(world: &Path, original: &Path) {
    for entry in WalkDir::new(world.join("data"))
        .into_iter()
        .filter_map(Result::ok)
    {
        if entry
            .path()
            .extension()
            .is_some_and(|extension| extension == "json")
        {
            let text = fs::read_to_string(entry.path()).unwrap();
            let json = |path: &Path| {
                let text = serde_json::to_string(&path.to_string_lossy()).unwrap();
                text.trim_matches('"').to_string()
            };
            let moved = text.replace(&json(original), &json(world));
            fs::write(entry.path(), moved).unwrap();
        }
    }
}

/// Opens the app on a copy of the disk after a kill. Everything has to be as
/// in `before` or as in `after`, and the history has to agree.
fn check_opening(shot: &Path, before: &Files, after: &Files, undone: bool, what: &str) {
    let mut state = open(shot);
    let album = shot.join("album");
    let now = files(&album);
    let entries = state.undo_stack.len();
    let is_done = entries == usize::from(!undone);
    assert_eq!(&now, if is_done { after } else { before }, "{what}");
    assert!(!has_note(&shot.join("data")), "{what}: the note stayed");
    // With nothing in the album itself, it opens with its subfolders.
    let found = scan_folder(&album, state.scan_recursive).unwrap();
    assert_eq!(state.items.len(), found.len(), "{what}");
    if entries == 1 {
        let result = state.undo_last().unwrap();
        assert!(result.success, "{what}: {}", result.message_key);
        assert_eq!(
            &files(&album),
            if undone { after } else { before },
            "{what}: undo"
        );
    }
    // It works as if nothing had happened.
    assert!(run(&mut state, BlockAction::Trash).success, "{what}");
}

/// Kills `act` after each change that it makes to the disk, and the recovery
/// of each of those after each change of its own.
fn kill_everywhere(bench: &Bench, undone: bool, act: impl FnOnce(&mut AppState)) {
    let world = bench.world();
    let before = files(&bench.album);
    let mut state = bench.open();
    let shots = record(&world, &bench.dir.path().join("shots"), || act(&mut state));
    drop(state);
    let after = files(&bench.album);
    assert_ne!(before, after);

    let mut reverted = 0;
    for (moment, shot) in shots.iter().enumerate() {
        relocate(shot, &world);
        let again = bench.dir.path().join("again").join(moment.to_string());
        if has_note(&shot.join("data")) {
            let live = bench.dir.path().join(format!("live-{moment}"));
            copy_tree(shot, &live);
            relocate(&live, shot);
            let seconds = record(&live, &again, || drop(open(&live)));
            for (second, shot) in seconds.iter().enumerate() {
                relocate(shot, &live);
                let what = format!("killed at {moment} and again at {second}");
                check_opening(shot, &before, &after, undone, &what);
            }
            reverted += 1;
            fs::remove_dir_all(&live).unwrap();
            fs::remove_dir_all(&again).unwrap();
        }
        check_opening(
            shot,
            &before,
            &after,
            undone,
            &format!("killed at {moment}"),
        );
    }
    assert!(reverted > 3);
}

const PAIR: [&str; 5] = ["a.jpg", "a.mp4", "a.xmp", "b.jpg", "c.jpg"];

#[test]
fn killing_a_move_at_any_moment_reverts_or_finishes_it() {
    let bench = Bench::new(&PAIR);
    kill_everywhere(&bench, false, |state| {
        assert!(run(state, to_folder("trips/2024")).success);
    });
}

#[test]
fn killing_a_deletion_at_any_moment_reverts_or_finishes_it() {
    let bench = Bench::new(&PAIR);
    kill_everywhere(&bench, false, |state| {
        assert!(run(state, BlockAction::Trash).success);
    });
}

/// `n_002` becomes `n_001`, which becomes `n_002`, and `x` has the name that
/// `n_003` leaves.
#[test]
fn killing_a_rename_in_a_chain_at_any_moment_reverts_or_finishes_it() {
    let bench = Bench::new(&["n_002.jpg", "n_001.jpg", "x.jpg", "n_003.jpg"]);
    kill_everywhere(&bench, false, |state| {
        let request = request(state, to_name("n"));
        assert!(state.run_block(&request, None, &|_| true).unwrap().success);
    });
}

#[test]
fn killing_a_move_to_another_disk_at_any_moment_leaves_no_copy() {
    let bench = Bench::new(&["a.jpg", "b.jpg"]);
    let _disk = faults::inject(&bench.album.join("trips"), Fault::OtherDisk);
    let before = files(&bench.album);
    let mut state = bench.open();
    let shots = record(&bench.world(), &bench.dir.path().join("shots"), || {
        assert!(run(&mut state, to_folder("trips")).success);
    });
    let after = files(&bench.album);
    for (moment, shot) in shots.iter().enumerate() {
        relocate(shot, &bench.world());
        let state = open(shot);
        let mut now = files(&shot.join("album"));
        // A copy without its name yet goes later: nobody can tell that it is
        // not being written.
        let is_copy = |name: &String| name.contains(".qmo-tmp-move-");
        let has_copy = now.keys().any(is_copy);
        now.retain(|name, _| !is_copy(name) && !(has_copy && name == "trips/"));
        let expected = if state.undo_stack.is_empty() {
            &before
        } else {
            &after
        };
        assert_eq!(&now, expected, "killed at {moment}");
    }
}

#[test]
fn killing_an_undo_at_any_moment_reverts_or_finishes_it() {
    let bench = Bench::new(&PAIR);
    let mut state = bench.open();
    assert!(run(&mut state, to_folder("trips")).success);
    drop(state);
    kill_everywhere(&bench, true, |state| {
        assert!(state.undo_last().unwrap().success);
    });

    let bench = Bench::new(&["n_002.jpg", "n_001.jpg", "x.jpg"]);
    let mut state = bench.open();
    assert!(run(&mut state, to_name("n")).success);
    drop(state);
    kill_everywhere(&bench, true, |state| {
        assert!(state.undo_last().unwrap().success);
    });
}

// --- Not being able to go back ----------------------------------------------

/// The app died halfway and someone used the name of a file meanwhile.
#[test]
fn what_cannot_go_back_is_told_and_can_be_undone_later() {
    let bench = Bench::new(&["a.jpg", "b.jpg", "c.jpg"]);
    let mut state = bench.open();
    let shots = record(&bench.world(), &bench.dir.path().join("shots"), || {
        run(&mut state, to_folder("trips"));
    });
    let halfway = shots.iter().find(|shot| {
        let album = shot.join("album");
        album.join("trips/b.jpg").exists() && !album.join("trips/c.jpg").exists()
    });
    let shot = halfway.unwrap();
    relocate(shot, &bench.world());
    let album = shot.join("album");
    fs::write(album.join("a.jpg"), "stranger").unwrap();

    let mut state = open(shot);
    assert_eq!(names(&album), ["a.jpg", "b.jpg", "c.jpg", "trips/a.jpg"]);
    let told = state.storage.notices.take();
    let told = told
        .iter()
        .find(|notice| notice.key == "bulk.partly")
        .unwrap();
    assert_eq!(told.args["count"], "1");
    assert_eq!(told.args["files"], "a.jpg → trips/a.jpg");

    let result = state.undo_last().unwrap();
    assert_eq!(result.message_key, "action.undoBlocked");
    fs::remove_file(album.join("a.jpg")).unwrap();
    assert!(state.undo_last().unwrap().success);
    assert_eq!(names(&album), ["a.jpg", "b.jpg", "c.jpg"]);
    assert_eq!(
        fs::read_to_string(album.join("a.jpg")).unwrap(),
        "content of a.jpg"
    );
    assert_eq!(state.items.len(), 3);
}

#[test]
fn a_file_that_does_not_return_while_the_app_is_open_is_told_too() {
    let bench = Bench::new(&["a.jpg", "b.jpg", "c.jpg"]);
    let mut state = bench.open();
    let request = request(&state, to_folder("trips"));
    let result = state.run_block(&request, None, &|step| {
        if step.done == 2 {
            fs::write(bench.album.join("a.jpg"), "stranger").unwrap();
            return false;
        }
        true
    });
    let result = result.unwrap();
    assert_eq!(result.message_key, "bulk.partly");
    assert_eq!(
        names(&bench.album),
        ["a.jpg", "b.jpg", "c.jpg", "trips/a.jpg"]
    );
    assert!(!bench.note());
    fs::remove_file(bench.album.join("a.jpg")).unwrap();
    assert!(state.undo_last().unwrap().success);
    assert_eq!(names(&bench.album), ["a.jpg", "b.jpg", "c.jpg"]);
}

/// Nothing stays under a name that only the app knows.
#[test]
fn a_file_of_a_chain_that_cannot_return_gets_a_visible_name() {
    let bench = Bench::new(&["n_002.jpg", "n_001.jpg"]);
    let mut state = bench.open();
    let request = request(&state, to_name("n"));
    let result = state.run_block(&request, None, &|step| {
        if step.done == 2 {
            // Both are waiting for their names.
            fs::write(bench.album.join("n_001.jpg"), "stranger").unwrap();
            return false;
        }
        true
    });
    assert_eq!(result.unwrap().message_key, "bulk.partly");
    let now = files(&bench.album);
    assert_eq!(now.len(), 3);
    assert!(now.keys().all(|name| !name.starts_with('.')), "{now:?}");
    let contents: Vec<&str> = now.values().map(|(content, _)| content.as_str()).collect();
    for expected in ["stranger", "content of n_001.jpg", "content of n_002.jpg"] {
        assert!(contents.contains(&expected));
    }
}

#[test]
fn a_block_waits_for_a_disk_that_went_away_and_reverts_when_it_is_back() {
    let bench = Bench::new(&["a.jpg", "b.jpg"]);
    let before = files(&bench.album);
    let mut state = bench.open();
    let request = request(&state, to_folder("trips"));
    let away = bench.world().join("away");
    let result = state.run_block(&request, None, &|step| {
        if step.done == 1 {
            fs::rename(&bench.album, &away).unwrap();
            fs::write(&bench.album, "not a folder").unwrap();
        }
        true
    });
    assert_eq!(result.unwrap().message_key, "bulk.postponed");
    assert!(bench.note());

    fs::remove_file(&bench.album).unwrap();
    fs::rename(&away, &bench.album).unwrap();
    // Without closing the app, the next action settles it first.
    assert!(run(&mut state, BlockAction::Trash).success);
    assert!(state.undo_last().unwrap().success);
    assert_eq!(files(&bench.album), before);
    assert!(!bench.note());
}

// --- Destinations -----------------------------------------------------------

#[test]
fn a_destination_that_fails_leaves_everything_as_it_was() {
    let cases = [
        (vec![Fault::OtherDisk, Fault::Full], "bulk.noSpace"),
        (
            vec![Fault::Refuses(ErrorKind::PermissionDenied)],
            "bulk.denied",
        ),
        (vec![Fault::Refuses(ErrorKind::StorageFull)], "bulk.noSpace"),
    ];
    for (broken, message) in cases {
        let bench = Bench::new(&["a.jpg", "b.jpg"]);
        let before = files(&bench.album);
        let mut state = bench.open();
        let trips = bench.album.join("trips");
        let guards: Vec<_> = broken
            .iter()
            .map(|fault| faults::inject(&trips, *fault))
            .collect();
        assert_eq!(run(&mut state, to_folder("trips")).message_key, message);
        assert_eq!(files(&bench.album), before);
        assert!(state.undo_stack.is_empty() && !bench.note());
        drop(guards);
        assert!(run(&mut state, to_folder("trips")).success);
    }
}

#[test]
fn another_disk_receives_the_files_and_gives_them_back() {
    let bench = Bench::new(&["a.jpg", "b.jpg"]);
    let before = files(&bench.album);
    let _disk = faults::inject(&bench.album.join("trips"), Fault::OtherDisk);
    let mut state = bench.open();
    assert!(run(&mut state, to_folder("trips")).success);
    assert_eq!(names(&bench.album), ["trips/a.jpg", "trips/b.jpg"]);
    assert!(state.undo_last().unwrap().success);
    assert_eq!(files(&bench.album), before);
}

/// Windows only: elsewhere an open file can be moved.
#[cfg(windows)]
#[test]
fn a_file_open_in_another_program_leaves_everything_as_it_was() {
    use std::os::windows::fs::OpenOptionsExt;
    let bench = Bench::new(&["a.jpg", "b.jpg", "c.jpg"]);
    let before = files(&bench.album);
    let mut state = bench.open();
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(bench.album.join("c.jpg"))
        .unwrap();
    let result = run(&mut state, to_folder("trips"));
    assert_eq!(result.message_key, "bulk.held");
    assert_eq!(result.message_args["name"], "c.jpg");
    drop(held);
    assert_eq!(files(&bench.album), before);
}

#[test]
fn nothing_moves_if_it_cannot_be_written_down_first() {
    let bench = Bench::new(&["a.jpg", "b.jpg"]);
    let before = files(&bench.album);
    let mut state = bench.open();
    let id = state.workspace_id.clone().unwrap();
    let _full = writing::inject(&state.storage.block_file(&id), writing::Fault::Fails);
    assert_eq!(
        run(&mut state, to_folder("trips")).message_key,
        "bulk.notSaved"
    );
    assert_eq!(files(&bench.album), before);
}

/// The history was never saved, so the files have to say the same.
#[test]
fn a_block_whose_history_was_not_saved_is_reverted_on_opening() {
    let bench = Bench::new(&["a.jpg", "b.jpg"]);
    let before = files(&bench.album);
    let mut state = bench.open();
    let id = state.workspace_id.clone().unwrap();
    let session = bench
        .data()
        .join("workspaces")
        .join(id.as_str())
        .join("session.json");
    let full = writing::inject(&session, writing::Fault::Fails);
    assert!(run(&mut state, to_folder("trips")).success);
    assert!(bench.note());
    // Without a history, nothing else that needs one can start.
    assert!(!state.undo_last().unwrap().success);
    let killed = bench.dir.path().join("killed");
    copy_tree(&bench.world(), &killed);
    drop((full, state));
    relocate(&killed, &bench.world());
    let state = open(&killed);
    assert!(state.undo_stack.is_empty());
    assert_eq!(files(&killed.join("album")), before);
    assert_eq!(notices(&state), ["storage.blockReverted"]);
}

// --- Names ------------------------------------------------------------------

fn chosen(bench: &Bench, wanted: &[&str], naming: Naming) -> Vec<(String, String)> {
    let items = scan_folder(&bench.album, true).unwrap();
    let wanted: Vec<_> = wanted
        .iter()
        .map(|name| items.iter().find(|item| item.id == bench.id(name)).unwrap())
        .collect();
    let relative = |path: &str| {
        let path = Path::new(path).strip_prefix(&bench.album).unwrap();
        path.to_string_lossy().replace('\\', "/")
    };
    choose(&wanted, naming)
        .unwrap()
        .iter()
        .flat_map(|group| &group.moves)
        .map(|pair| (relative(&pair.from), relative(&pair.to)))
        .collect()
}

fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> {
    let pairs = expected
        .iter()
        .map(|(from, to)| (from.to_string(), to.to_string()));
    pairs.collect()
}

#[test]
fn a_live_photo_and_its_sidecars_always_get_the_same_name() {
    let bench = Bench::new(&[
        "IMG_1.HEIC",
        "IMG_1.MOV",
        "IMG_1.AAE",
        "IMG_1.HEIC.xmp",
        "b.jpg",
        "b.txt",
    ]);
    let count = Naming::Count {
        base: "trip",
        start: 9,
    };
    assert_eq!(
        chosen(&bench, &["b.jpg", "IMG_1.HEIC"], count),
        pairs(&[
            ("b.jpg", "trip_009.jpg"),
            ("IMG_1.HEIC", "trip_010.heic"),
            ("IMG_1.MOV", "trip_010.mov"),
            ("IMG_1.AAE", "trip_010.aae"),
            ("IMG_1.HEIC.xmp", "trip_010.heic.xmp"),
        ])
    );
    // One name taken is enough to change them all.
    bench.write("trips/img_1.mov", "another", DATE);
    let trips = bench.album.join("trips");
    let names = chosen(&bench, &["IMG_1.HEIC"], Naming::KeepIn(&trips));
    if cfg!(any(windows, target_os = "macos")) {
        assert_eq!(names[0].1, "trips/IMG_1_001.HEIC");
        assert_eq!(names[3].1, "trips/IMG_1_001.HEIC.xmp");
    }
}

#[test]
fn a_sidecar_stays_with_a_file_of_its_name_that_stays() {
    let bench = Bench::new(&["a.jpg", "a.dng", "a.xmp"]);
    let trips = bench.album.join("trips");
    assert_eq!(
        chosen(&bench, &["a.jpg"], Naming::KeepIn(&trips)),
        pairs(&[("a.jpg", "trips/a.jpg")])
    );
}

#[test]
fn names_never_repeat_nor_make_a_live_photo_of_strangers() {
    let bench = Bench::new(&[
        "one/a.jpg",
        "two/a.jpg",
        "two/A.png",
        "three/a.mp4",
        "trips/a.gif",
    ]);
    let trips = bench.album.join("trips");
    let names = chosen(
        &bench,
        &["one/a.jpg", "two/a.jpg", "three/a.mp4"],
        Naming::KeepIn(&trips),
    );
    assert_eq!(
        names,
        pairs(&[
            ("one/a.jpg", "trips/a.jpg"),
            ("two/a.jpg", "trips/a_001.jpg"),
            ("three/a.mp4", "trips/a_002.mp4"),
        ])
    );
}

#[test]
fn numbers_that_are_taken_are_skipped_and_those_of_the_block_are_not() {
    let bench = Bench::new(&["n_001.jpg", "n_002.mp4", "N_003.txt", "x.jpg"]);
    let count = Naming::Count {
        base: "n",
        start: 1,
    };
    let expected = if cfg!(any(windows, target_os = "macos")) {
        "n_004.jpg"
    } else {
        "n_003.jpg"
    };
    assert_eq!(
        chosen(&bench, &["x.jpg", "n_001.jpg"], count),
        pairs(&[("x.jpg", "n_001.jpg"), ("n_001.jpg", expected)])
    );
}

/// `a` → `b` and `b` → `a`, and names that only change in their case.
#[test]
fn files_exchange_their_names() {
    let bench = Bench::new(&["n_002.jpg", "n_001.jpg", "N_003.JPG"]);
    let before = files(&bench.album);
    let mut state = bench.open();
    let mut request = request(&state, to_name("n"));
    request.files = ["n_002.jpg", "n_001.jpg", "N_003.JPG"]
        .map(|name| bench.id(name))
        .into();
    let result = state.run_block(&request, None, &|_| true).unwrap();
    assert!(result.success, "{}", result.message_key);
    let now = files(&bench.album);
    assert_eq!(now["n_001.jpg"].0, "content of n_002.jpg");
    assert_eq!(now["n_002.jpg"].0, "content of n_001.jpg");
    assert_eq!(now["n_003.jpg"].0, "content of N_003.JPG");
    assert!(state.undo_last().unwrap().success);
    assert_eq!(files(&bench.album), before);
    let mut queue = ids(&state);
    queue.sort();
    assert_eq!(queue, ["N_003.JPG", "n_001.jpg", "n_002.jpg"]);
}

// --- Files in use, and undoing ----------------------------------------------

#[test]
fn files_of_a_job_are_known_before_starting_and_stop_the_block() {
    let bench = Bench::new(&["a.jpg", "a.mp4", "b.jpg"]);
    let before = files(&bench.album);
    let mut state = bench.open();
    let locks = state.locks.clone();
    let _job = locks.claim(&[bench.album.join("a.mp4")], &[]).unwrap();
    let mut request = request(&state, to_folder("trips"));
    let preview = state.preview_block(&request).unwrap();
    assert_eq!(preview.count, 2);
    let used: Vec<_> = preview
        .in_use
        .iter()
        .map(|file| file.name.as_str())
        .collect();
    assert_eq!(used, ["a.jpg"]);

    let result = state.run_block(&request, None, &|_| true).unwrap();
    assert_eq!(result.message_key, "action.fileInUse");
    assert_eq!(files(&bench.album), before);

    // Without it, which is what the user can accept.
    request.files.retain(|id| *id != preview.in_use[0].id);
    assert!(state.run_block(&request, None, &|_| true).unwrap().success);
    assert_eq!(names(&bench.album), ["a.jpg", "a.mp4", "trips/b.jpg"]);
}

#[test]
fn a_preview_that_is_old_does_nothing() {
    let bench = Bench::new(&["a.jpg"]);
    let mut state = bench.open();
    let request = request(&state, to_name("n"));
    let signature = state.preview_block(&request).unwrap().signature;
    bench.write("n_001.jpg", "arrived later", DATE);
    let result = state
        .run_block(&request, Some(&signature), &|_| true)
        .unwrap();
    assert_eq!(result.message_key, "bulk.changed");
    let preview = state.preview_block(&request).unwrap();
    assert_eq!(
        (preview.names[0].to.as_str(), preview.renamed),
        ("n_002.jpg", 1)
    );
}

#[test]
fn undoing_a_block_never_replaces_a_file_and_reverts_if_it_fails() {
    let bench = Bench::new(&["a.jpg", "b.jpg", "c.jpg"]);
    let mut state = bench.open();
    assert!(run(&mut state, to_folder("trips")).success);
    fs::write(bench.album.join("b.jpg"), "stranger").unwrap();
    let blocked = files(&bench.album);
    let result = state.undo_last().unwrap();
    assert_eq!(result.message_key, "action.undoBlocked");
    assert_eq!(result.message_args["name"], "b.jpg");
    assert_eq!(files(&bench.album), blocked);
    fs::remove_file(bench.album.join("b.jpg")).unwrap();

    // This one appears when the undo is halfway.
    let moved = files(&bench.album);
    let stranger = bench.album.join("c.jpg");
    let result = state.undo_last_watched(&|step| {
        if step.done == 2 {
            fs::write(&stranger, "stranger").unwrap();
        }
        true
    });
    assert_eq!(result.unwrap().message_key, "action.undoBlocked");
    fs::remove_file(&stranger).unwrap();
    assert_eq!(files(&bench.album), moved);
    assert_eq!(state.undo_stack.len(), 1);

    fs::remove_file(bench.album.join("trips/a.jpg")).unwrap();
    assert_eq!(state.undo_last().unwrap().message_key, "action.undoMissing");
    bench.write("a.jpg", "put back by hand", DATE);
    assert!(state.undo_last().unwrap().success);
    assert_eq!(names(&bench.album), ["a.jpg", "b.jpg", "c.jpg"]);
    assert_eq!(state.items.len(), 3);
}

// --- The queue --------------------------------------------------------------

#[test]
fn the_review_stays_on_its_file_or_goes_to_the_next_one() {
    let bench = Bench::with_photos(6);
    let mut state = bench.open();
    let current = |state: &AppState| state.current_item().unwrap().file_name.clone();
    state.go_to(&bench.id("photo_003.jpg"));
    let some = |names: &[usize], action| BlockRequest {
        files: names
            .iter()
            .map(|n| bench.id(&format!("photo_{n:03}.jpg")))
            .collect(),
        action,
    };
    let go = |_| true;

    state
        .run_block(&some(&[0, 5], BlockAction::Trash), None, &go)
        .unwrap();
    assert_eq!(current(&state), "photo_003.jpg");
    state
        .run_block(&some(&[1, 3], to_folder("trips")), None, &go)
        .unwrap();
    assert_eq!(current(&state), "photo_004.jpg");
    assert_eq!(state.stats.moved, 2);
    assert_eq!(state.recent_folders, ["trips"]);

    state.undo_last().unwrap();
    assert_eq!(current(&state), "photo_003.jpg");
    assert_eq!(state.stats.moved, 0);
    state.undo_last().unwrap();
    assert_eq!(current(&state), "photo_003.jpg");
    assert_eq!(ids(&state).len(), 6);
    assert_eq!(state.list_items().processed.len(), 0);

    // The same after opening the album again.
    state
        .run_block(&some(&[3, 2], to_name("n")), None, &go)
        .unwrap();
    assert_eq!(current(&state), "photo_004.jpg");
    assert_eq!(state.list_items().processed.len(), 2);
    drop(state);
    let mut state = bench.open();
    assert_eq!(current(&state), "photo_004.jpg");
    assert_eq!(state.list_items().processed.len(), 2);
    state.undo_last().unwrap();
    assert_eq!(current(&state), "photo_003.jpg");
}

#[test]
fn undoing_a_rename_leaves_done_what_was_done_before() {
    let bench = Bench::with_photos(3);
    let mut state = bench.open();
    state.rename_current("first").unwrap();
    let done = state.list_items().processed;
    run(&mut state, to_name("n"));
    assert_eq!(state.list_items().processed.len(), 3);
    assert!(state.to_frontend_state().session_complete);
    state.undo_last().unwrap();
    assert_eq!(state.list_items().processed, done);
    assert!(!state.to_frontend_state().session_complete);
    assert_ne!(state.current_item().unwrap().file_name, "first.jpg");
}

#[test]
fn every_order_of_the_queue_survives_a_rename_and_its_undo() {
    for mode in [
        SortMode::FileName,
        SortMode::ModifiedDate,
        SortMode::ExifDate,
    ] {
        let bench = Bench::with_photos(5);
        let mut state = bench.open();
        state.set_options(mode, false, state.rename_mode).unwrap();
        let before = ids(&state);
        let mut request = request(&state, to_name("a"));
        request.files.reverse();
        assert!(state.run_block(&request, None, &|_| true).unwrap().success);
        assert_eq!(ids(&state).len(), 5);
        state.undo_last().unwrap();
        assert_eq!(ids(&state), before);
    }
}

#[test]
fn cuts_that_were_not_exported_follow_their_video() {
    let bench = Bench::new(&["n_002.mp4", "n_001.mp4"]);
    let mut state = bench.open();
    let storage = Arc::clone(&state.storage);
    let edit = |start: u64| {
        let keep = serde_json::json!({ "keep": [{ "start_ms": start, "end_ms": 9000 }] });
        serde_json::from_value::<crate::storage::VideoEdit>(keep).unwrap()
    };
    let start = |name: &str| {
        let opened = storage.open_edit(&bench.album.join(name)).unwrap();
        (
            opened.edit.map(|edit| edit.keep[0].start_ms),
            opened.changed,
        )
    };
    for (name, at) in [("n_001.mp4", 1), ("n_002.mp4", 2)] {
        let path = bench.album.join(name);
        let version = storage.open_edit(&path).unwrap().version;
        storage.save_edit(&path, &version, Some(&edit(at))).unwrap();
    }
    let mut request = request(&state, to_name("n"));
    request.files = ["n_002.mp4", "n_001.mp4"].map(|name| bench.id(name)).into();
    assert!(state.run_block(&request, None, &|_| true).unwrap().success);
    // They exchanged names, and one is worked on again.
    assert_eq!(start("n_001.mp4"), (Some(2), false));
    assert_eq!(start("n_002.mp4"), (Some(1), false));
    let path = bench.album.join("n_001.mp4");
    let version = storage.open_edit(&path).unwrap().version;
    storage.save_edit(&path, &version, Some(&edit(5))).unwrap();
    assert_eq!(start("n_002.mp4"), (Some(1), false));

    state.undo_last().unwrap();
    assert_eq!(start("n_002.mp4"), (Some(5), false));
    assert_eq!(start("n_001.mp4"), (Some(1), false));
    run(&mut state, to_folder("trips"));
    assert_eq!(start("trips/n_002.mp4"), (Some(5), false));
}

#[test]
fn the_note_says_what_each_file_was() {
    let bench = Bench::new(&["a.jpg", "b.jpg"]);
    let mut state = bench.open();
    let request = request(&state, to_folder("trips"));
    let id = state.workspace_id.clone().unwrap();
    let file = state.storage.block_file(&id);
    let expected = Fingerprint::of(&bench.album.join("a.jpg")).unwrap();
    let result = state.run_block(&request, None, &|_| {
        let note: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert_eq!(note["moves"][0]["from"], "a.jpg");
        assert_eq!(note["moves"][0]["to"], "trips/a.jpg");
        assert_eq!(note["moves"][0]["file"]["size"], expected.size);
        true
    });
    assert!(result.unwrap().success);
}

// --- A note that stays while the app is open --------------------------------

/// Moves the first of two files and loses the disk, which then comes back.
fn postponed(bench: &Bench, state: &mut AppState) {
    let request = request(state, to_folder("trips"));
    let away = bench.world().join("away");
    let result = state.run_block(&request, None, &|step| {
        if step.done == 1 {
            fs::rename(&bench.album, &away).unwrap();
            fs::write(&bench.album, "not a folder").unwrap();
        }
        true
    });
    assert_eq!(result.unwrap().message_key, "bulk.postponed");
    fs::remove_file(&bench.album).unwrap();
    fs::rename(&away, &bench.album).unwrap();
    assert!(bench.note());
    assert_eq!(names(&bench.album), ["b.jpg", "trips/a.jpg"]);
}

/// Acting on a file that is about to go back would leave a history that the
/// next block contradicts.
#[test]
fn any_other_action_first_puts_back_what_was_cut_short() {
    type Act = fn(&mut AppState) -> ActionResult;
    let actions: [Act; 5] = [
        |state| state.rename_current("new").unwrap(),
        |state| state.trash_current().unwrap(),
        |state| {
            state
                .move_current_to_folder(Some("x".into()), None)
                .unwrap()
        },
        |state| {
            let state = Mutex::new(std::mem::replace(
                state,
                AppState::new(tempfile::tempdir().unwrap().path().into()),
            ));
            crate::trim::trim_current_video(&state, 0.0, 1.0).unwrap()
        },
        |state| {
            let paths = state.items[0].paths.clone();
            let key = state.settle_before_using(&paths).unwrap_err();
            state.fail(&key)
        },
    ];
    for act in actions {
        let bench = Bench::new(&["a.jpg", "b.jpg"]);
        let before = files(&bench.album);
        let mut state = bench.open();
        postponed(&bench, &mut state);
        // The file on screen may be another one now, so the user has to look.
        assert_eq!(act(&mut state).message_key, "bulk.putBack");
        assert_eq!(files(&bench.album), before);
        assert!(!bench.note());
    }
}

#[test]
fn undoing_one_file_first_puts_back_what_was_cut_short() {
    let bench = Bench::new(&["a.jpg", "b.jpg", "c.jpg"]);
    let before = files(&bench.album);
    let mut state = bench.open();
    state.go_to(&bench.id("c.jpg"));
    assert!(state.trash_current().unwrap().success);
    let mut request = request(&state, to_folder("trips"));
    request.files = vec![bench.id("a.jpg"), bench.id("b.jpg")];
    let away = bench.world().join("away");
    let result = state.run_block(&request, None, &|step| {
        if step.done == 1 {
            fs::rename(&bench.album, &away).unwrap();
            fs::write(&bench.album, "not a folder").unwrap();
        }
        true
    });
    assert_eq!(result.unwrap().message_key, "bulk.postponed");
    fs::remove_file(&bench.album).unwrap();
    fs::rename(&away, &bench.album).unwrap();
    assert!(state.undo_last().unwrap().success);
    let mut now = files(&bench.album);
    now.remove("_deleted/");
    assert_eq!(now, before);
    assert!(!bench.note());
}

/// The editor and the batch also work on albums that are not open.
#[test]
fn a_job_on_a_closed_album_first_puts_back_what_was_cut_short() {
    let bench = Bench::new(&["a.jpg", "b.jpg"]);
    let before = files(&bench.album);
    let mut state = bench.open();
    postponed(&bench, &mut state);
    state.close_workspace().unwrap();
    assert!(bench.note());
    let other = bench.dir.path().join("elsewhere.jpg");
    state.settle_before_using(&[other]).unwrap();
    assert!(bench.note());
    let moved = bench.album.join("trips").join("a.jpg");
    assert_eq!(
        state.settle_before_using(&[moved]).unwrap_err(),
        "bulk.putBack"
    );
    assert_eq!(files(&bench.album), before);
    assert!(!bench.note());
}

/// A note of a block that finished, whose file cannot be deleted, does not
/// revert anything nor stop the next action.
#[test]
fn a_finished_block_is_never_reverted_even_if_its_note_stays() {
    let bench = Bench::new(&["a.jpg", "b.jpg", "c.jpg"]);
    let mut state = bench.open();
    let id = state.workspace_id.clone().unwrap();
    let note = state.storage.block_file(&id);
    let kept = Mutex::new(Vec::new());
    let mut request = request(&state, to_folder("trips"));
    request.files.truncate(2);
    let result = state.run_block(&request, None, &|_| {
        *kept.lock().unwrap() = fs::read(&note).unwrap();
        true
    });
    assert!(result.unwrap().success);
    fs::write(&note, kept.into_inner().unwrap()).unwrap();
    state.go_to(&bench.id("c.jpg"));
    assert!(state.trash_current().unwrap().success);
    assert_eq!(
        names(&bench.album),
        ["_deleted/c.jpg", "trips/a.jpg", "trips/b.jpg"]
    );
}

/// Someone put another file under the name that ours was given.
#[test]
fn a_file_that_is_not_ours_is_never_moved() {
    for has_original in [false, true] {
        let bench = Bench::new(&["a.jpg", "b.jpg"]);
        let mut state = bench.open();
        postponed(&bench, &mut state);
        fs::write(bench.album.join("trips/a.jpg"), "a file of someone else").unwrap();
        if has_original {
            fs::write(bench.album.join("a.jpg"), "and another one").unwrap();
        }
        let before = files(&bench.album);
        drop(state);
        let state = bench.open();
        assert_eq!(files(&bench.album), before);
        let told = state.storage.notices.take();
        let told = told
            .iter()
            .find(|notice| notice.key == "bulk.lost")
            .unwrap();
        assert_eq!(told.args["files"], "a.jpg");
        assert!(!bench.note());
    }
}

/// FAT disks keep the dates in steps of two seconds.
#[test]
fn a_date_that_another_disk_rounded_is_still_the_same_file() {
    let bench = Bench::new(&["a.jpg", "b.jpg"]);
    let mut state = bench.open();
    postponed(&bench, &mut state);
    let moved = bench.album.join("trips").join("a.jpg");
    filetime::set_file_mtime(&moved, FileTime::from_unix_time(DATE + 1, 0)).unwrap();
    drop(state);
    drop(bench.open());
    assert_eq!(names(&bench.album), ["a.jpg", "b.jpg"]);
}

/// A video can take minutes to get to another disk.
#[test]
fn a_large_file_on_its_way_to_another_disk_can_be_cancelled() {
    let bench = Bench::new(&["a.jpg"]);
    let large = vec![7u8; 48 << 20];
    fs::write(bench.album.join("b.mp4"), &large).unwrap();
    let _disk = faults::inject(&bench.album.join("trips"), Fault::OtherDisk);
    let mut state = bench.open();
    let request = request(&state, to_folder("trips"));
    let parts = Mutex::new(Vec::new());
    let result = state.run_block(&request, None, &|step| {
        let mut parts = parts.lock().unwrap();
        parts.push(step.part);
        !(cfg!(windows) && step.part > 0.2 && step.part < 1.0)
    });
    let parts = parts.into_inner().unwrap();
    // The first one arrives before anything moves.
    assert_eq!(parts[0], 0.0);
    if cfg!(windows) {
        assert_eq!(result.unwrap().message_key, "bulk.cancelled");
        // `a.jpg` got there whole, and this one stopped on its way.
        assert!(*parts.last().unwrap() < 0.5, "{parts:?}");
        let left = fs::read_dir(&bench.album).unwrap();
        let mut left: Vec<_> = left.map(|entry| entry.unwrap().file_name()).collect();
        left.sort();
        assert_eq!(left, ["a.jpg", "b.mp4"]);
        assert_eq!(fs::read(bench.album.join("b.mp4")).unwrap(), large);
    }
}

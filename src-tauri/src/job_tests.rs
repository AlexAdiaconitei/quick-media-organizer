//! Jobs as the window sees them: through commands, with an encoder that waits
//! to be told to finish.

mod backups;
mod resume;

use crate::batch::desktop::{resume_in_background, EncoderSource, JobGate};
use crate::batch::runner::{CutWork, MediaEncoder};
use crate::cut::{CutError, CutRequest, PreparedCut};
use crate::file_locks::FileLocks;
use crate::ipc_tests::{FakeFfmpeg, TestApp};
use crate::path_util::TRIM_TEMP_PREFIX;
use crate::video::{EncodeRequest, CANCELLED};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::Manager;

const TIMEOUT: Duration = Duration::from_secs(20);

struct HeldEncoder {
    started: Mutex<Sender<String>>,
    release: Mutex<Receiver<()>>,
}

impl HeldEncoder {
    /// Until it is released or cancelled.
    fn hold(&self, input: &Path, cancel: &AtomicBool) -> bool {
        let name = input.file_name().unwrap().to_string_lossy().into_owned();
        let _ = self.started.lock().unwrap().send(name);
        let release = self.release.lock().unwrap();
        loop {
            if cancel.load(Ordering::Relaxed) {
                return false;
            }
            match release.recv_timeout(Duration::from_millis(5)) {
                Ok(()) => return true,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return false,
            }
        }
    }
}

impl MediaEncoder for HeldEncoder {
    fn probe_duration(&self, _: &Path) -> Option<f64> {
        Some(10.0)
    }

    fn encode(&self, request: EncodeRequest<'_>) -> Result<(), String> {
        (request.on_progress)(0.5);
        if !self.hold(request.input, request.cancel) {
            return Err(CANCELLED.into());
        }
        fs::write(request.output, b"small").map_err(|error| error.to_string())
    }

    fn cut(&self, request: &CutRequest, work: CutWork<'_>) -> Result<PreparedCut, CutError> {
        let source = Path::new(&request.source);
        // What a crash would leave.
        let draft = format!("{TRIM_TEMP_PREFIX}{}0.mp4", work.temp_tag);
        let draft = source.with_file_name(draft);
        fs::write(&draft, b"half").unwrap();
        (work.on_progress)(0.5);
        if !self.hold(source, work.cancel) {
            return Err(CutError::Cancelled);
        }
        fs::remove_file(&draft).unwrap();
        let name = request.keep[0].name.as_deref().unwrap_or_default();
        if source.with_file_name(format!("{name}.broken")).exists() {
            return Err(CutError::Unreliable("test".into()));
        }
        let content = b"cut";
        Ok(PreparedCut::fake(
            request,
            content,
            "mp4",
            work.backup_dir,
            work.temp_tag,
        ))
    }
}

struct Bench {
    app: TestApp,
    started: Receiver<String>,
    release: Sender<()>,
}

impl Bench {
    /// Like opening the app: jobs that were interrupted go on.
    fn new(data: &Path) -> Self {
        let (started, has_started) = channel();
        let (release, released) = channel();
        let encoder: Arc<dyn MediaEncoder> = Arc::new(HeldEncoder {
            started: Mutex::new(started),
            release: Mutex::new(released),
        });
        let app = TestApp::unopened(data, FakeFfmpeg::default(), |_| {
            EncoderSource(Box::new(move || Ok(Arc::clone(&encoder))))
        });
        resume_in_background(app.app.handle());
        drop(app.app.state::<JobGate>().enter());
        Self {
            app,
            started: has_started,
            release,
        }
    }

    fn open(data: &Path, album: &Path) -> Self {
        let bench = Self::new(data);
        bench.ok("open_folder", json!({ "path": album }));
        bench
    }

    fn ok(&self, command: &str, args: Value) -> Value {
        self.app.call(command, args).result.unwrap()
    }

    fn error(&self, command: &str, args: Value) -> Value {
        self.app.call(command, args).result.unwrap_err()
    }

    fn convert(&self, paths: &[&Path], output: Value) -> String {
        let settings = json!({ "output": output, "skip_if_savings_below_pct": null });
        let args = json!({ "paths": paths, "settings": settings });
        id_of(&self.ok("start_batch_job", args))
    }

    fn cut(&self, source: &Path, destination: Value) -> String {
        let args = json!({ "request": cut_request(source, destination) });
        id_of(&self.ok("start_cut_job", args))
    }

    /// The name of the file that is being worked on.
    fn wait_for_start(&self) -> String {
        self.started.recv_timeout(TIMEOUT).expect("nothing started")
    }

    fn release(&self) {
        self.release.send(()).unwrap();
    }

    fn job(&self, id: &str) -> Value {
        let jobs = self.ok("list_jobs", json!({}));
        let found = jobs.as_array().unwrap().iter().find(|job| id_of(job) == id);
        found.expect("no such job").clone()
    }

    fn wait_for_end(&self, id: &str) -> Value {
        let deadline = Instant::now() + TIMEOUT;
        while self.job(id)["running"] == true {
            assert!(Instant::now() < deadline, "{id} never ended");
            std::thread::sleep(Duration::from_millis(5));
        }
        self.job(id)
    }

    fn finish(&self, id: &str) -> Value {
        self.release();
        self.wait_for_end(id);
        self.finalize(id)
    }

    fn finalize(&self, id: &str) -> Value {
        let mut answer = self.ok("finalize_batch_job", json!({ "jobId": id }));
        assert_eq!(answer["notice"], Value::Null);
        answer["state"].take()
    }

    /// Returns its identifier.
    fn open_album(&self, album: &Path) -> Value {
        self.ok("open_folder", json!({ "path": album }))["workspace_id"].clone()
    }
}

fn id_of(job: &Value) -> String {
    job["job_id"].as_str().unwrap().to_string()
}

fn cut_request(source: &Path, destination: Value) -> Value {
    json!({
        "source": source,
        "keep": [{ "start_ms": 0, "end_ms": 4000 }],
        "output": "joined",
        "precision": { "mode": "keyframe" },
        "destination": destination,
    })
}

fn subfolder() -> Value {
    json!({ "mode": "subfolder", "name": "_optimized" })
}

fn replace() -> Value {
    json!({ "mode": "replace_original", "backup": true, "confirmed": true })
}

fn replace_with_cut() -> Value {
    json!({ "mode": "replace_original", "confirmed": true })
}

/// The files, with a content that no result has. Sorted by name.
fn album(dir: &Path, names: &[&str]) -> (PathBuf, Vec<PathBuf>) {
    let album = dir.join("album");
    fs::create_dir_all(&album).unwrap();
    let files: Vec<PathBuf> = names.iter().map(|name| album.join(name)).collect();
    for (index, file) in files.iter().enumerate() {
        fs::write(file, format!("the original of {}", file.display())).unwrap();
        let time = filetime::FileTime::from_unix_time(1_600_000_000 + index as i64, 0);
        filetime::set_file_mtime(file, time).unwrap();
    }
    (album, files)
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| !name.starts_with(".quick"))
        .collect();
    names.sort();
    names
}

/// H19.
#[test]
fn only_the_files_of_a_job_are_busy() {
    let dir = tempfile::tempdir().unwrap();
    let (album, files) = album(dir.path(), &["a.jpg", "b.jpg"]);
    let bench = Bench::open(&dir.path().join("data"), &album);
    let job = bench.convert(&[&files[0]], replace());
    bench.wait_for_start();

    for (command, args) in [
        ("rename_current", json!({ "name": "beach" })),
        ("trash_current", json!({})),
        (
            "move_current_to_folder",
            json!({ "folder": "trip", "name": null }),
        ),
    ] {
        let refused = bench.ok(command, args);
        assert_eq!(refused["success"], false, "{command}");
        assert_eq!(refused["message_key"], "action.fileInUse", "{command}");
        assert_eq!(refused["message_args"]["name"], "a.jpg", "{command}");
        assert_eq!(refused["state"]["stats"]["renamed"], 0);
    }
    assert_eq!(names(&album), ["a.jpg", "b.jpg"].map(String::from).to_vec());

    bench.ok("skip_current", json!({ "delta": 1 }));
    let renamed = bench.ok("rename_current", json!({ "name": "beach" }));
    assert_eq!(renamed["success"], true);
    assert!(album.join("beach.jpg").exists());
    // Undoing that has nothing to do with the job either.
    assert_eq!(bench.ok("undo_last", json!({}))["success"], true);

    bench.finish(&job);
    bench.ok("skip_current", json!({ "delta": -1 }));
    let renamed = bench.ok("rename_current", json!({ "name": "beach" }));
    assert_eq!(renamed["success"], true, "{renamed}");
}

#[test]
fn half_of_a_live_photo_keeps_both_files_busy() {
    let dir = tempfile::tempdir().unwrap();
    let (album, files) = album(dir.path(), &["a.heic", "a.mov"]);
    let bench = Bench::open(&dir.path().join("data"), &album);
    let state = bench.ok("get_state", json!({}));
    assert_eq!(state["item"]["paths"].as_array().unwrap().len(), 2);
    bench.cut(&files[1], json!({ "mode": "sibling" }));
    bench.wait_for_start();

    let refused = bench.ok("trash_current", json!({}));
    assert_eq!(refused["message_key"], "action.fileInUse");
    assert!(files.iter().all(|file| file.exists()));
}

#[test]
fn undo_waits_for_the_files_of_a_job() {
    let dir = tempfile::tempdir().unwrap();
    let (album, _) = album(dir.path(), &["a.jpg", "b.jpg"]);
    let bench = Bench::open(&dir.path().join("data"), &album);
    bench.ok("rename_current", json!({ "name": "beach" }));
    let job = bench.convert(&[&album.join("beach.jpg")], subfolder());
    bench.wait_for_start();

    let refused = bench.ok("undo_last", json!({}));
    assert_eq!(refused["message_key"], "action.fileInUse");
    assert!(album.join("beach.jpg").exists());

    bench.finish(&job);
    assert_eq!(bench.ok("undo_last", json!({}))["success"], true);
    assert!(album.join("a.jpg").exists());
}

#[test]
fn jobs_take_turns_and_cancelling_one_leaves_the_others_alone() {
    let dir = tempfile::tempdir().unwrap();
    let (album, files) = album(dir.path(), &["a.jpg", "b.mp4", "c.jpg", "d.jpg"]);
    let bench = Bench::open(&dir.path().join("data"), &album);
    let first = bench.convert(&[&files[0]], subfolder());
    let second = bench.cut(&files[1], json!({ "mode": "sibling" }));
    let third = bench.convert(&[&files[2]], subfolder());
    let fourth = bench.convert(&[&files[3]], subfolder());

    assert_eq!(bench.wait_for_start(), "a.jpg");
    assert_eq!(bench.job(&first)["queued"], false);
    assert_eq!(bench.job(&second)["queued"], true);

    // One that waits: it ends at once, and its file is free.
    bench.ok("cancel_batch_job", json!({ "jobId": third }));
    let cancelled = bench.wait_for_end(&third);
    assert_eq!(cancelled["cancelled"], true);
    assert_eq!(cancelled["items"][0]["state"], "cancelled");
    assert_eq!(bench.job(&first)["running"], true);

    bench.release();
    assert_eq!(bench.wait_for_start(), "b.mp4");
    assert_eq!(bench.job(&first)["done"], 1);

    // The one that runs.
    bench.ok("cancel_batch_job", json!({ "jobId": second }));
    assert_eq!(bench.wait_for_start(), "d.jpg");
    assert_eq!(bench.job(&second)["items"][0]["state"], "cancelled");
    bench.release();
    assert_eq!(bench.wait_for_end(&fourth)["done"], 1);
    assert_eq!(names(&album.join("_optimized")), ["a.jpg", "d.jpg"]);
}

#[test]
fn two_jobs_never_choose_the_same_name() {
    let dir = tempfile::tempdir().unwrap();
    let (album, files) = album(dir.path(), &["a.jpg", "b.jpg"]);
    let bench = Bench::open(&dir.path().join("data"), &album);
    let first = bench.convert(&[&files[0]], subfolder());
    let second = bench.convert(&[&files[0]], subfolder());
    bench.wait_for_start();
    let output = |id: &str| bench.job(id)["items"][0]["output_path"].clone();
    assert_ne!(output(&first), output(&second));

    // Nor does a job touch what another one is going to replace.
    let third = bench.convert(&[&files[1]], replace());
    let settings = json!({ "output": replace() });
    let args = json!({ "paths": [files[1]], "settings": settings });
    assert_eq!(bench.error("start_batch_job", args), "jobs.fileInUse");
    let fourth = bench.convert(&[&files[0], &files[1]], subfolder());
    let item = &bench.job(&fourth)["items"][1];
    assert_eq!(item["state"], "skipped");
    assert_eq!(item["error"], "jobs.fileInUse");
    assert_eq!(bench.job(&third)["queued"], true);
}

#[test]
fn a_new_video_joins_the_queue_without_moving_it() {
    let dir = tempfile::tempdir().unwrap();
    let (album, files) = album(dir.path(), &["a.mp4", "b.jpg", "c.jpg"]);
    let bench = Bench::open(&dir.path().join("data"), &album);
    let options = json!({
        "sortMode": "file_name", "scanRecursive": false, "renameMode": "free"
    });
    bench.ok("set_options", options);
    bench.ok("skip_current", json!({ "delta": 1 }));
    let job = bench.cut(&files[0], json!({ "mode": "sibling" }));
    bench.wait_for_start();

    let state = bench.finish(&job);

    assert_eq!(state["total"], 4);
    assert_eq!(state["item"]["file_name"], "b.jpg");
    assert_eq!(state["current_index"], 2, "a_cut.mp4 goes before it");
    assert_eq!(fs::read(album.join("a_cut.mp4")).unwrap(), b"cut");
    // Nothing was replaced, so there is nothing to undo.
    assert_eq!(bench.error("undo_last", json!({})), "Nothing to undo");
    assert_eq!(bench.finalize(&job)["total"], 4);
}

#[test]
fn a_cut_that_replaces_its_video_can_be_undone() {
    let dir = tempfile::tempdir().unwrap();
    let (album, files) = album(dir.path(), &["a.mts", "b.jpg"]);
    let original = fs::read(&files[0]).unwrap();
    let bench = Bench::open(&dir.path().join("data"), &album);
    let unconfirmed = cut_request(&files[0], json!({ "mode": "replace_original" }));
    bench.error("start_cut_job", json!({ "request": unconfirmed }));
    let job = bench.cut(&files[0], replace_with_cut());
    bench.wait_for_start();
    bench.release();
    bench.wait_for_end(&job);

    // Until it can be undone, the new file is not to be touched.
    let locks = &bench.app.app.state::<crate::file_locks::FileLocks>();
    assert!(locks.is_in_use(&files[0]));
    let notes = || {
        let backups = album.join(".quick-media-organizer/backups");
        let files = fs::read_dir(backups).unwrap();
        files
            .filter(|file| crate::cut::TrimNote::is_note(&file.as_ref().unwrap().path()))
            .count()
    };
    assert_eq!(notes(), 1);
    let state = bench.finalize(&job);
    assert_eq!(notes(), 0);
    assert!(!locks.is_in_use(&files[0]));
    assert_eq!(state["item"]["file_name"], "a.mp4", "the same video");

    let undone = bench.ok("undo_last", json!({}));
    assert_eq!(undone["success"], true);
    assert_eq!(undone["state"]["item"]["file_name"], "a.mts");
    assert_eq!(fs::read(&files[0]).unwrap(), original);
    assert!(!album.join("a.mp4").exists());
}

#[test]
fn originals_are_kept_where_the_user_was_told() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("album/trip")).unwrap();
    let names = ["a.jpg", "trip/b.jpg", "trip/c.mp4", "../loose.mp4"];
    let (album, files) = album(dir.path(), &names);
    let loose = dir.path().join("loose.mp4");
    let bench = Bench::open(&dir.path().join("data"), &album);
    let told = |kind: &str, paths: &[&Path]| -> Vec<PathBuf> {
        let args = json!({ "kind": kind, "paths": paths });
        let folders = bench.ok("get_backup_folders", args);
        let folders = folders.as_array().unwrap().iter();
        folders
            .map(|folder| folder.as_str().unwrap().into())
            .collect()
    };
    let content = |file: &Path| fs::read(file).unwrap();
    let kept = |folder: &Path| -> Vec<Vec<u8>> {
        let files = fs::read_dir(folder).unwrap();
        files.map(|file| content(&file.unwrap().path())).collect()
    };

    for (video, home) in [(&files[2], &album), (&loose, &dir.path().to_path_buf())] {
        let original = content(video);
        let folders = told("cut", &[video]);
        assert_eq!(folders.len(), 1);
        assert!(folders[0].starts_with(home.join(".quick-media-organizer")));
        let job = bench.cut(video, replace_with_cut());
        bench.wait_for_start();
        bench.release();
        bench.wait_for_end(&job);
        assert!(kept(&folders[0]).contains(&original), "{}", video.display());
    }

    let photos = [files[0].as_path(), files[1].as_path()];
    let originals = photos.map(content);
    let folders = told("convert", &[photos[0], photos[1], photos[1]]);
    assert_eq!(folders.len(), 2);
    let job = bench.convert(&photos, replace());
    bench.release();
    bench.release();
    bench.wait_for_end(&job);
    for (folder, original) in folders.iter().zip(&originals) {
        assert!(kept(folder).contains(original), "{}", folder.display());
    }
}

#[test]
fn an_interrupted_cut_starts_over_and_the_queue_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let (album, files) = album(dir.path(), &["a.mp4", "b.jpg"]);
    let before = Bench::open(&data, &album);
    let cut = before.cut(&files[0], json!({ "mode": "sibling" }));
    let conversion = before.convert(&[&files[1]], subfolder());
    before.wait_for_start();
    assert_eq!(names(&album).len(), 4, "{:?}", names(&album));

    // `before` stays as it was, as if it had been killed.
    let after = Bench::open(&data, &album);
    assert_eq!(after.wait_for_start(), "a.mp4");
    let drafts = names(&album);
    let drafts = drafts
        .iter()
        .filter(|name| name.starts_with(TRIM_TEMP_PREFIX));
    assert_eq!(drafts.count(), 1, "only the one of the new attempt");
    let refused = after.ok("trash_current", json!({}));
    assert_eq!(refused["message_key"], "action.fileInUse");
    after.release();
    assert_eq!(after.wait_for_start(), "b.jpg");
    after.release();
    after.wait_for_end(&conversion);
    assert_eq!(after.job(&cut)["done"], 1);
    assert_eq!(names(&album), ["_optimized", "a.mp4", "a_cut.mp4", "b.jpg"]);
}

/// The app died with the cut in place and before it could be undone.
#[test]
fn a_cut_that_was_already_in_place_is_not_cut_again() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let (album, files) = album(dir.path(), &["a.mp4"]);
    let original = fs::read(&files[0]).unwrap();
    let before = Bench::open(&data, &album);
    let job = before.cut(&files[0], replace_with_cut());
    before.wait_for_start();
    let request = serde_json::from_value(cut_request(&files[0], replace_with_cut())).unwrap();
    let backups = album.join(".quick-media-organizer/backups");
    let cut = PreparedCut::fake(&request, b"cut", "mp4", &backups, "");
    cut.publish().unwrap();

    let after = Bench::open(&data, &album);
    let status = after.wait_for_end(&job);
    assert_eq!(status["items"][0]["state"], "done", "{status}");
    after.finalize(&job);
    assert_eq!(fs::read(&files[0]).unwrap(), b"cut");
    assert_eq!(after.ok("undo_last", json!({}))["success"], true);
    assert_eq!(fs::read(&files[0]).unwrap(), original);
}

#[test]
fn each_piece_of_a_cut_is_an_item() {
    let dir = tempfile::tempdir().unwrap();
    let (album, files) = album(dir.path(), &["match.mp4"]);
    let bench = Bench::open(&dir.path().join("data"), &album);
    let mut request = cut_request(&files[0], json!({ "mode": "sibling" }));
    request["output"] = json!("separate");
    request["keep"] = json!([
        { "start_ms": 0, "end_ms": 4000 },
        { "start_ms": 2000, "end_ms": 6000, "name": "goal" },
    ]);
    let job = id_of(&bench.ok("start_cut_job", json!({ "request": request })));
    for _ in 0..2 {
        bench.wait_for_start();
        bench.release();
    }
    let status = bench.wait_for_end(&job);
    assert_eq!(
        (&status["kind"], &status["done"]),
        (&json!("cut"), &json!(2))
    );
    assert_eq!(names(&album), ["goal.mp4", "match.mp4", "match_01.mp4"]);
}

#[test]
fn a_clip_that_fails_stops_no_other_and_can_be_tried_again_alone() {
    let dir = tempfile::tempdir().unwrap();
    let (album, files) = album(dir.path(), &["match.mp4"]);
    let bench = Bench::open(&dir.path().join("data"), &album);
    fs::write(album.join("b.broken"), b"").unwrap();
    let clip =
        |start: u64, name: &str| json!({ "start_ms": start, "end_ms": start + 3000, "name": name });
    let run = |clips: Vec<Value>| {
        let mut request = cut_request(&files[0], json!({ "mode": "sibling" }));
        request["output"] = json!("separate");
        request["any_order"] = json!(true);
        let count = clips.len();
        request["keep"] = json!(clips);
        let job = id_of(&bench.ok("start_cut_job", json!({ "request": request })));
        for _ in 0..count {
            bench.wait_for_start();
            bench.release();
        }
        let status = bench.wait_for_end(&job);
        bench.finalize(&job);
        let states = status["items"].as_array().unwrap().iter();
        states.map(|item| item["state"].clone()).collect::<Vec<_>>()
    };

    // The last one first, and two that overlap.
    let states = run(vec![clip(9000, "a"), clip(1000, "b"), clip(2000, "c")]);
    assert_eq!(states, ["done", "failed", "done"]);
    assert_eq!(names(&album), ["a.mp4", "b.broken", "c.mp4", "match.mp4"]);

    fs::remove_file(album.join("b.broken")).unwrap();
    assert_eq!(run(vec![clip(1000, "b")]), ["done"]);
    assert_eq!(names(&album), ["a.mp4", "b.mp4", "c.mp4", "match.mp4"]);
}

/// The window asks for them again with the settings they had, also after a
/// restart.
#[test]
fn the_files_that_failed_can_be_converted_again_as_they_were() {
    let dir = tempfile::tempdir().unwrap();
    let (album, files) = album(dir.path(), &["a.mp4", "b.mp4"]);
    let data = dir.path().join("data");
    let before = Bench::open(&data, &album);
    let job = before.convert(&[&files[0]], subfolder());
    before.wait_for_start();

    // `before` stays as it was, as if it had been killed.
    let bench = Bench::open(&data, &album);
    bench.wait_for_start();
    bench.ok("cancel_batch_job", json!({ "jobId": job }));
    let over = bench.wait_for_end(&job);
    assert_eq!(over["items"][0]["state"], "cancelled");
    let again = json!({ "paths": [files[0]], "settings": over["settings"] });
    let again = id_of(&bench.ok("start_batch_job", again));
    bench.wait_for_start();
    bench.finish(&again);
    assert_eq!(names(&album.join("_optimized")), ["a.mp4"]);
}

/// Jobs saved before clips could be joined in any order do not say so.
#[test]
fn an_interrupted_cut_from_before_the_clips_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    let (album, files) = album(dir.path(), &["match.mp4"]);
    let data = dir.path().join("data");
    let before = Bench::open(&data, &album);
    let job = before.cut(&files[0], json!({ "mode": "sibling" }));
    before.wait_for_start();
    let file = data.join("jobs").join(format!("{job}.json"));
    let saved = fs::read(&file).unwrap();

    let mut old: Value = serde_json::from_slice(&saved).unwrap();
    let text = old.to_string();
    remove_key(&mut old, "any_order");
    assert_ne!(old.to_string(), text);
    fs::write(&file, old.to_string()).unwrap();

    let after = Bench::new(&data);
    after.wait_for_start();
    after.release();
    assert_eq!(after.wait_for_end(&job)["items"][0]["state"], "done");
    assert_eq!(names(&album), ["match.mp4", "match_cut.mp4"]);
}

fn remove_key(value: &mut Value, key: &str) {
    match value {
        Value::Object(fields) => {
            fields.remove(key);
            fields.values_mut().for_each(|field| remove_key(field, key));
        }
        Value::Array(items) => items.iter_mut().for_each(|item| remove_key(item, key)),
        _ => {}
    }
}

/// Someone saves a file where the result was going to be.
#[test]
fn a_result_never_lands_on_a_file_that_appeared_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    let (album, files) = album(dir.path(), &["a.jpg"]);
    let bench = Bench::open(&dir.path().join("data"), &album);
    let job = bench.convert(&[&files[0]], subfolder());
    bench.wait_for_start();
    let theirs = album.join("_optimized/a.jpg");
    fs::write(&theirs, b"theirs").unwrap();
    bench.release();
    let item = bench.wait_for_end(&job)["items"][0].clone();
    assert_eq!(item["state"], "done");
    assert_eq!(fs::read(&theirs).unwrap(), b"theirs");
    let ours = album.join("_optimized").join("a (2).jpg");
    assert_eq!(item["output_path"], json!(ours));
    assert_eq!(fs::read(&ours).unwrap(), b"small");
}

/// Two workspaces with a job each, and a third one open when they end.
#[test]
fn each_job_is_recorded_in_its_own_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let (first, photos) = album(&dir.path().join("1"), &["a.jpg", "b.jpg"]);
    let (second, videos) = album(&dir.path().join("2"), &["a.jpg", "b.mts", "c.jpg"]);
    let (third, _) = album(&dir.path().join("3"), &["x.jpg", "y.jpg"]);
    let photo = fs::read(&photos[0]).unwrap();
    let video = fs::read(&videos[1]).unwrap();
    let bench = Bench::new(&dir.path().join("data"));

    let first_id = bench.open_album(&first);
    let conversion = bench.convert(&[&photos[0]], replace());
    let second_id = bench.open_album(&second);
    let options = json!({
        "sortMode": "file_name", "scanRecursive": false, "renameMode": "free"
    });
    bench.ok("set_options", options);
    bench.ok("skip_current", json!({ "delta": 1 }));
    let cut = bench.cut(&videos[1], replace_with_cut());
    bench.open_album(&third);
    bench.ok("skip_current", json!({ "delta": 1 }));
    assert_eq!(bench.job(&conversion)["workspace_id"], first_id);
    assert_eq!(bench.job(&cut)["workspace_id"], second_id);
    assert_eq!(bench.job(&cut)["workspace_root"], json!(second));

    for id in [&conversion, &cut] {
        bench.wait_for_start();
        let state = bench.finish(id);
        assert_eq!(state["folder_path"], json!(third));
        assert_eq!(
            (&state["total"], &state["current_index"]),
            (&json!(2), &json!(1))
        );
    }
    assert_eq!(bench.error("undo_last", json!({})), "Nothing to undo");
    assert_eq!(fs::read(&photos[0]).unwrap(), b"small");
    assert!(!videos[1].exists());

    let state = bench.ok("open_workspace", json!({ "id": second_id }));
    assert_eq!(state["item"]["file_name"], "b.mp4", "still on that video");
    assert_eq!(bench.ok("undo_last", json!({}))["success"], true);
    assert_eq!(fs::read(&videos[1]).unwrap(), video);
    assert_eq!(names(&second), ["a.jpg", "b.mts", "c.jpg"]);
    assert_eq!(bench.error("undo_last", json!({})), "Nothing to undo");
    bench.ok("open_workspace", json!({ "id": first_id }));
    assert_eq!(bench.ok("undo_last", json!({}))["success"], true);
    assert_eq!(fs::read(&photos[0]).unwrap(), photo);
}

#[test]
fn a_workspace_with_jobs_stays_on_the_list_and_where_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let (first, files) = album(&dir.path().join("1"), &["a.jpg"]);
    let (second, others) = album(&dir.path().join("2"), &["b.jpg"]);
    let bench = Bench::new(&dir.path().join("data"));
    let first_id = bench.open_album(&first);
    bench.convert(&[&files[0]], subfolder());
    let second_id = bench.open_album(&second);
    let queued = bench.convert(&[&others[0]], replace());
    bench.open_album(&first);
    bench.wait_for_start();
    let elsewhere = dir.path().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();

    let refuses = || {
        for confirmed in [false, true] {
            let args = json!({ "id": second_id, "confirmed": confirmed });
            let error = bench.error("remove_workspace", args);
            assert_eq!(error, "storage.unfinishedJobs");
            let args = json!({ "id": second_id, "path": elsewhere, "confirmed": confirmed });
            let error = bench.error("relocate_workspace", args);
            assert_eq!(error, "storage.unfinishedJobs");
        }
        let listed = bench.ok("list_workspaces", json!({}));
        assert_eq!(listed.as_array().unwrap().len(), 2);
    };
    refuses();
    bench.release();
    assert_eq!(bench.wait_for_start(), "b.jpg");
    bench.release();
    assert_eq!(bench.wait_for_end(&queued)["done"], 1);
    // It still has to be recorded.
    refuses();
    bench.finalize(&queued);
    bench.ok("remove_workspace", json!({ "id": second_id }));
    let listed = bench.ok("list_workspaces", json!({}));
    assert_eq!(listed[0]["id"], first_id);
    assert_eq!(listed.as_array().unwrap().len(), 1);
}

/// Neither its checkpoint, nor its note, nor its files are let go.
#[test]
fn a_job_is_not_over_until_its_undo_is_saved() {
    use crate::storage::json::faults::{inject, Fault};

    for is_open in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let (album, files) = album(dir.path(), &["a.mp4"]);
        let original = fs::read(&files[0]).unwrap();
        let backups = album.join(".quick-media-organizer/backups");
        let before = Bench::new(&data);
        let id = before.open_album(&album);
        let job = before.cut(&files[0], replace_with_cut());
        before.wait_for_start();
        before.release();
        before.wait_for_end(&job);
        if !is_open {
            before.ok("close_workspace", json!({}));
        }

        let session = data.join("workspaces").join(id.as_str().unwrap());
        let fault = inject(&session.join("session.json"), Fault::Fails);
        before.error("finalize_batch_job", json!({ "jobId": job }));
        assert_eq!(before.job(&job)["finalized"], false);
        assert_eq!(fs::read_dir(&backups).unwrap().count(), 2, "with its note");
        let checkpoint = data.join("jobs").join(format!("{job}.json"));
        assert!(checkpoint.exists());
        let locks = before.app.app.state::<crate::file_locks::FileLocks>();
        assert!(locks.is_in_use(&files[0]));
        drop(fault);

        // Either now or after a restart.
        let after = if is_open { before } else { Bench::new(&data) };
        after.wait_for_end(&job);
        after.finalize(&job);
        assert!(!checkpoint.exists());
        assert_eq!(fs::read_dir(&backups).unwrap().count(), 1);
        after.open_album(&album);
        assert_eq!(after.ok("undo_last", json!({}))["success"], true);
        assert_eq!(fs::read(&files[0]).unwrap(), original);
    }
}

#[test]
fn recording_a_job_from_many_places_at_once_leaves_one_undo() {
    let dir = tempfile::tempdir().unwrap();
    let (album, files) = album(dir.path(), &["a.jpg", "b.jpg"]);
    let original = fs::read(&files[0]).unwrap();
    let bench = Bench::open(&dir.path().join("data"), &album);
    let job = bench.convert(&[&files[0]], replace());
    bench.wait_for_start();
    bench.release();
    bench.wait_for_end(&job);

    let app = bench.app.app.handle();
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                crate::batch::desktop::finalize_job(app, &job)
                    .map(drop)
                    .unwrap()
            });
        }
    });
    assert_eq!(bench.ok("undo_last", json!({}))["success"], true);
    assert_eq!(fs::read(&files[0]).unwrap(), original);
    assert_eq!(bench.error("undo_last", json!({})), "Nothing to undo");
}

#[test]
fn cancelling_a_job_as_it_ends_keeps_its_undo() {
    for round in 0..40 {
        let dir = tempfile::tempdir().unwrap();
        let (album, files) = album(dir.path(), &["a.jpg", "b.jpg"]);
        let original = fs::read(&files[0]).unwrap();
        let bench = Bench::open(&dir.path().join("data"), &album);
        let job = bench.convert(&[&files[0]], replace());
        bench.wait_for_start();
        bench.release();
        // Each round lands a little later in the replacement.
        std::thread::sleep(Duration::from_micros(round * 500));
        bench.ok("cancel_batch_job", json!({ "jobId": job }));
        bench.wait_for_end(&job);
        bench.finalize(&job);
        if fs::read(&files[0]).unwrap() != original {
            assert_eq!(bench.ok("undo_last", json!({}))["success"], true);
        }
        assert_eq!(fs::read(&files[0]).unwrap(), original);
        assert!(!bench.app.app.state::<FileLocks>().is_in_use(&files[0]));
    }
}

/// The app itself reads the videos of an album that was just opened, and
/// ffprobe does not let anyone rename them meanwhile.
#[cfg(windows)]
#[test]
fn a_file_that_is_being_read_is_replaced_once_it_is_free() {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ_AND_WRITE: u32 = 3;

    let dir = tempfile::tempdir().unwrap();
    let (album, files) = album(dir.path(), &["a.jpg", "b.mp4"]);
    let bench = Bench::open(&dir.path().join("data"), &album);
    let start = |file: &Path| match file.extension() {
        Some(kind) if kind == "mp4" => bench.cut(file, replace_with_cut()),
        _ => bench.convert(&[file], replace()),
    };
    for file in &files {
        let job = start(file);
        bench.wait_for_start();
        let reader = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ_AND_WRITE)
            .open(file)
            .unwrap();
        bench.release();
        std::thread::sleep(Duration::from_millis(400));
        drop(reader);
        let status = bench.wait_for_end(&job);
        assert_eq!(status["items"][0]["state"], "done", "{status}");
    }
}

#[cfg(windows)]
#[test]
fn undoing_waits_for_whoever_is_reading_the_result() {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ_AND_WRITE: u32 = 3;

    let dir = tempfile::tempdir().unwrap();
    let (album, files) = album(dir.path(), &["a.mp4"]);
    let original = fs::read(&files[0]).unwrap();
    let bench = Bench::open(&dir.path().join("data"), &album);
    let job = bench.cut(&files[0], replace_with_cut());
    bench.wait_for_start();
    bench.release();
    bench.wait_for_end(&job);
    bench.finalize(&job);

    let reader = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ_AND_WRITE)
        .open(&files[0])
        .unwrap();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            drop(reader);
        });
        assert_eq!(bench.ok("undo_last", json!({}))["success"], true);
    });
    assert_eq!(fs::read(&files[0]).unwrap(), original);
}

//! Jobs that go on after the app was killed, with the disk as it was at each
//! moment of the run, and jobs whose disk is not there.

use super::*;
use crate::fs_util::{copy_file_preserve, steps};
use crate::storage::json::faults::{inject, Fault};
use walkdir::WalkDir;

const LEGACY: &str = include_str!("../batch/fixtures/v0.2.0-active.json");

fn copy_tree(from: &Path, to: &Path) {
    for entry in WalkDir::new(from).into_iter().filter_map(Result::ok) {
        let place = to.join(entry.path().strip_prefix(from).unwrap());
        if entry.file_type().is_dir() {
            fs::create_dir_all(&place).unwrap();
        } else {
            // Another thread can be halfway through one of its own.
            let _ = copy_file_preserve(entry.path(), &place);
        }
    }
}

/// Nothing that only this app knows about is left among the files.
fn hidden(album: &Path) -> Vec<String> {
    WalkDir::new(album)
        .into_iter()
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(".qmo-") || name.starts_with(TRIM_TEMP_PREFIX))
        .collect()
}

fn checkpoint_path(data: &Path, job: &str) -> PathBuf {
    data.join("jobs").join(format!("{job}.json"))
}

fn read_json(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn checkpoint(data: &Path, job: &str) -> Value {
    read_json(&checkpoint_path(data, job))
}

/// What 0.2.0 would have written. It never said that a file was being worked
/// on.
pub(super) fn make_legacy(data: &Path, job: &str) {
    let mut old = checkpoint(data, job);
    for name in ["schema_version", "sequence", "publishing", "folders"] {
        old.as_object_mut().unwrap().remove(name);
    }
    for item in old["job"]["items"].as_array_mut().unwrap() {
        if item["state"] == "running" {
            item["state"] = json!("pending");
        }
    }
    for plan in old["plans"].as_array_mut().unwrap() {
        for name in ["input_file", "overwritten_file"] {
            plan.as_object_mut().unwrap().remove(name);
        }
    }
    fs::remove_dir_all(data.join("jobs")).unwrap();
    fs::create_dir_all(data.join("batch-jobs")).unwrap();
    fs::write(data.join("batch-jobs/active.json"), old.to_string()).unwrap();
}

impl Bench {
    /// Lets everything that is still to be done be done.
    pub(super) fn run_to_the_end(&self, job: &str) -> Value {
        let deadline = Instant::now() + TIMEOUT;
        while self.job(job)["running"] == true {
            assert!(Instant::now() < deadline, "{job} never ended");
            if self.started.recv_timeout(Duration::from_millis(5)).is_ok() {
                self.release();
            }
        }
        self.job(job)
    }

    fn notices(&self) -> Vec<String> {
        let storage = self.app.app.state::<Arc<crate::storage::Storage>>();
        let notices = storage.notices.take();
        notices.into_iter().map(|notice| notice.key).collect()
    }
}

/// Runs `act` and keeps in `shots` how `world` was after each change that it
/// made to the disk. Returns how many there were.
fn record<T>(world: &Path, shots: &Path, act: impl FnOnce() -> T) -> (T, usize) {
    let count = Arc::new(Mutex::new(0));
    let (from, to, counter) = (world.to_owned(), shots.to_owned(), Arc::clone(&count));
    let watch = steps::watch(world, move || {
        let mut count = counter.lock().unwrap();
        copy_tree(&from, &to.join(count.to_string()));
        *count += 1;
    });
    let result = act();
    drop(watch);
    let moments = *count.lock().unwrap();
    (result, moments)
}

/// A job of one file, and the disk at every moment where it can be killed.
pub(super) struct Killed {
    dir: tempfile::TempDir,
    pub(super) job: String,
    pub(super) moments: usize,
}

impl Killed {
    pub(super) fn new(names: &[&str], start: impl FnOnce(&Bench, &[PathBuf]) -> String) -> Self {
        Self::beside(names, |_| (), start)
    }

    /// `prepare` leaves in the album what was there before the job.
    fn beside(
        names: &[&str],
        prepare: impl FnOnce(&Path),
        start: impl FnOnce(&Bench, &[PathBuf]) -> String,
    ) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let world = dir.path().join("world");
        let (album, files) = album(&world, names);
        prepare(&album);
        let bench = Bench::open(&world.join("data"), &album);
        let job = start(&bench, &files);
        bench.wait_for_start();
        let (status, moments) = record(&world, &dir.path().join("shots"), || {
            bench.release();
            bench.wait_for_end(&job)
        });
        assert_eq!(status["items"][0]["state"], "done", "{status}");
        assert!(moments > 1, "nothing was seen");
        Self { dir, job, moments }
    }

    fn world(&self) -> PathBuf {
        self.dir.path().join("world")
    }

    pub(super) fn album(&self) -> PathBuf {
        self.world().join("album")
    }

    pub(super) fn data(&self) -> PathBuf {
        self.world().join("data")
    }

    /// Puts the disk as it was then.
    pub(super) fn go_back_to(&self, moment: usize) {
        self.go_back("shots", moment);
    }

    fn go_back(&self, shots: &str, moment: usize) {
        for folder in ["album", "data"] {
            // The app of the previous moment may still be letting go of it.
            let deadline = Instant::now() + TIMEOUT;
            let folder = self.world().join(folder);
            while let Err(error) = fs::remove_dir_all(&folder) {
                assert!(Instant::now() < deadline, "{error}");
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        let shot = self.dir.path().join(shots).join(moment.to_string());
        copy_tree(&shot, &self.world());
    }

    fn reopen(&self) -> (Bench, Value) {
        let after = Bench::open(&self.data(), &self.album());
        let status = after.run_to_the_end(&self.job);
        after.finalize(&self.job);
        (after, status)
    }

    /// Kills the app that goes on with the job too, at every moment of it, and
    /// opens it once more.
    fn kill_again(&self, shots: &str, mut check: impl FnMut(usize, &Bench, &Value)) {
        let ((), moments) = record(&self.world(), &self.dir.path().join(shots), || {
            let again = Bench::open(&self.data(), &self.album());
            again.run_to_the_end(&self.job);
        });
        assert!(moments > 0, "nothing was seen");
        for moment in 0..moments {
            self.go_back(shots, moment);
            let (after, status) = self.reopen();
            check(moment, &after, &status);
        }
    }
}

pub(super) fn start_replacing(backup: bool) -> impl FnOnce(&Bench, &[PathBuf]) -> String {
    move |bench, files| {
        let output = json!({ "mode": "replace_original", "backup": backup, "confirmed": true });
        let settings = json!({
            "output": output,
            "image": { "format": "jpeg" },
            "on_conflict": "overwrite",
            "skip_if_savings_below_pct": null,
        });
        let args = json!({ "paths": [files[0]], "settings": settings });
        id_of(&bench.ok("start_batch_job", args))
    }
}

/// What an older version of the photo left when the app was closed.
const OLD_LEFTOVER: &str = "a much older version of this photo, left aside by another job";

fn leave_leftovers(album: &Path) {
    for name in ["a.jpg", "a.png"] {
        let name = format!(".qmo-replacing-20200101_000000_000000000-{name}");
        fs::write(album.join(name), OLD_LEFTOVER).unwrap();
    }
}

fn count_leftovers(album: &Path) -> usize {
    let files = WalkDir::new(album).into_iter().filter_map(Result::ok);
    files
        .filter(|entry| fs::read(entry.path()).is_ok_and(|file| file == OLD_LEFTOVER.as_bytes()))
        .count()
}

/// Photos to replace, with their neighbours and with backup or not.
#[derive(Clone, Copy, Debug)]
struct Replacing {
    names: [&'static str; 2],
    backup: bool,
}

impl Replacing {
    /// Each in its own thread and with its own files.
    fn each(act: impl Fn(Self) + Sync) {
        std::thread::scope(|scope| {
            for names in [["a.jpg", "z.jpg"], ["a.png", "z.jpg"], ["a.png", "a.jpg"]] {
                for backup in [true, false] {
                    let act = &act;
                    scope.spawn(move || act(Self { names, backup }));
                }
            }
        });
    }

    /// The photo was converted once and has a way back, if one was asked for.
    fn check(self, album: &Path, after: &Bench, status: &Value, legacy: bool, case: &str) {
        let case = format!("{self:?} legacy={legacy} {case}");
        assert_eq!(fs::read(album.join("a.jpg")).unwrap(), b"small", "{case}");
        let item = &status["items"][0];
        // 0.2.0 did not say which file it was going to leave.
        if item["state"] != "done" {
            assert!(legacy && !self.backup, "{case}: {item}");
            return;
        }
        let undone = after.app.call("undo_last", json!({})).result;
        if self.backup {
            assert_eq!(undone.unwrap()["success"], true, "{case}");
            let again = after.error("undo_last", json!({}));
            assert_eq!(again, "Nothing to undo", "{case}");
        } else if undone.is_err() {
            return;
        }
        for name in self.names {
            let expected = format!("the original of {}", album.join(name).display());
            match fs::read_to_string(album.join(name)) {
                Ok(restored) => assert_eq!(restored, expected, "{case}"),
                // It was replaced for good, as asked.
                Err(_) => assert!(!self.backup && name == self.names[0], "{case}"),
            }
        }
    }
}

/// Whatever the moment, the photo ends up converted once and with a way back.
#[test]
fn a_replacement_killed_at_any_moment_is_finished_or_done_again() {
    Replacing::each(|photo| {
        let killed = Killed::new(&photo.names, start_replacing(photo.backup));
        for moment in 0..killed.moments {
            for legacy in [false, true] {
                killed.go_back_to(moment);
                if legacy {
                    make_legacy(&killed.data(), &killed.job);
                }
                let (after, status) = killed.reopen();
                let (album, case) = (killed.album(), format!("{photo:?} {moment} {legacy}"));
                assert_eq!(hidden(&album), [""; 0], "{case}");
                assert!(!album.join("a.png").exists(), "{case}");
                photo.check(&album, &after, &status, legacy, &moment.to_string());
            }
        }
    });
}

/// Undoing must not bring back another version, nor may that one be lost: it
/// can be the only copy.
#[test]
fn an_old_leftover_is_never_taken_for_the_original() {
    Replacing::each(|photo| {
        let start = start_replacing(photo.backup);
        let killed = Killed::beside(&photo.names, leave_leftovers, start);
        for moment in 0..killed.moments {
            for legacy in [false, true] {
                killed.go_back_to(moment);
                if legacy {
                    make_legacy(&killed.data(), &killed.job);
                }
                let (after, status) = killed.reopen();
                let (album, case) = (killed.album(), format!("{photo:?} {moment} {legacy}"));
                assert_eq!(count_leftovers(&album), 2, "{case}");
                photo.check(&album, &after, &status, legacy, &moment.to_string());
                assert_eq!(count_leftovers(&album), 2, "undone, {case}");
            }
        }
    });
}

/// Only from the moments when the photo is not in its place: the rest are like
/// being killed once.
#[test]
fn a_replacement_killed_twice_is_finished_or_done_again() {
    Replacing::each(|photo| {
        let killed = Killed::new(&photo.names, start_replacing(photo.backup));
        for moment in 0..killed.moments {
            for legacy in [false, true] {
                killed.go_back_to(moment);
                let album = killed.album();
                let original = fs::read_to_string(album.join(photo.names[0]));
                if original.is_ok_and(|text| text.starts_with("the original")) {
                    continue;
                }
                if legacy {
                    make_legacy(&killed.data(), &killed.job);
                }
                let shots = format!("again-{moment}-{legacy}");
                killed.kill_again(&shots, |second, after, status| {
                    let case = format!("{moment} and {second}");
                    assert_eq!(hidden(&album), [""; 0], "{photo:?} {legacy} {case}");
                    photo.check(&album, after, status, legacy, &case);
                });
            }
        }
    });
}

/// Videos to cut, and what they are called afterwards.
const CUTS: [(&str, &str); 2] = [("a.mp4", "a.mp4"), ("a.mts", "a.mp4")];

fn check_cut(
    album: &Path,
    (name, result): (&str, &str),
    after: &Bench,
    status: &Value,
    case: &str,
) {
    let case = format!("{name} {case}");
    assert_eq!(status["items"][0]["state"], "done", "{case}: {status}");
    assert_eq!(names(album), [result], "{case}");
    assert_eq!(fs::read(album.join(result)).unwrap(), b"cut", "{case}");
    assert_eq!(after.ok("undo_last", json!({}))["success"], true, "{case}");
    assert_eq!(
        after.error("undo_last", json!({})),
        "Nothing to undo",
        "{case}"
    );
    assert_eq!(names(album), [name], "{case}");
    let restored = fs::read_to_string(album.join(name)).unwrap();
    assert!(restored.starts_with("the original"), "{case}");
}

fn killed_cut(name: &str) -> Killed {
    Killed::new(&[name], |bench, files| {
        bench.cut(&files[0], replace_with_cut())
    })
}

#[test]
fn a_cut_killed_at_any_moment_is_finished_or_done_again() {
    for cut in CUTS {
        let killed = killed_cut(cut.0);
        for moment in 0..killed.moments {
            killed.go_back_to(moment);
            let (after, status) = killed.reopen();
            check_cut(&killed.album(), cut, &after, &status, &moment.to_string());
        }
    }
}

#[test]
fn a_cut_killed_twice_is_finished_or_done_again() {
    std::thread::scope(|scope| {
        for cut in CUTS {
            scope.spawn(move || {
                let killed = killed_cut(cut.0);
                for moment in 0..killed.moments {
                    killed.go_back_to(moment);
                    let album = killed.album();
                    let original = fs::read_to_string(album.join(cut.0));
                    if original.is_ok_and(|text| text.starts_with("the original")) {
                        continue;
                    }
                    killed.kill_again(&format!("again-{moment}"), |second, after, status| {
                        let case = format!("{moment} and {second}");
                        check_cut(&album, cut, after, status, &case);
                    });
                }
            });
        }
    });
}

/// Otherwise there would be another one, with a number.
#[test]
fn a_new_file_that_is_already_there_is_not_made_again() {
    let conversion = Killed::new(&["a.jpg"], |bench, files| {
        bench.convert(&[&files[0]], subfolder())
    });
    let cut = Killed::new(&["a.mp4"], |bench, files| {
        bench.cut(&files[0], json!({ "mode": "sibling" }))
    });
    for (killed, folder, expected) in [
        (&conversion, "album/_optimized", vec!["a.jpg"]),
        (&cut, "album", vec!["a.mp4", "a_cut.mp4"]),
    ] {
        for moment in 0..killed.moments {
            killed.go_back_to(moment);
            let (_, status) = killed.reopen();
            assert_eq!(status["items"][0]["state"], "done", "{moment}: {status}");
            assert_eq!(names(&killed.world().join(folder)), expected, "{moment}");
        }
    }
}

/// As 0.2.0 left it on disk, with `c.jpg` waiting to be converted.
#[test]
fn a_real_job_of_0_2_0_does_not_leave_the_only_original_hidden() {
    let dir = tempfile::tempdir().unwrap();
    let (data, album) = (dir.path().join("data"), dir.path().join("album"));
    let backups = album.join(".quick-media-organizer/batch-backups");
    fs::create_dir_all(&backups).unwrap();
    fs::create_dir_all(data.join("batch-jobs")).unwrap();
    fs::write(album.join("a.jpg"), b"done").unwrap();
    fs::write(backups.join("a_20260901_120001_1.jpg"), [b'a'; 1000]).unwrap();
    fs::write(album.join("b.jpg"), [b'b'; 1000]).unwrap();
    let aside = album.join(".qmo-replacing-20260901_120500_000000000-c.jpg");
    fs::write(&aside, [b'c'; 1000]).unwrap();
    let path = album.to_string_lossy().replace('\\', "\\\\");
    let separator = std::path::MAIN_SEPARATOR_STR.replace('\\', "\\\\");
    let old = LEGACY
        .replace("C:\\\\album\\\\", &format!("{path}{separator}"))
        .replace("C:\\\\album", &path)
        .replace("\"backup\": true", "\"backup\": false");
    fs::write(data.join("batch-jobs/active.json"), old).unwrap();

    let after = Bench::new(&data);
    let job = "job-20260901120000-1";
    let status = after.run_to_the_end(job);
    assert_eq!(status["done"], 3, "{status}");
    assert_eq!(names(&album), ["a.jpg", "b.jpg", "c.jpg"]);
    assert_eq!(fs::read(album.join("c.jpg")).unwrap(), b"small");
}

#[test]
fn a_file_is_written_down_before_it_is_worked_on() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let (album, files) = album(dir.path(), &["a.jpg"]);
    let bench = Bench::open(&data, &album);
    let job = bench.convert(&[&files[0]], replace());
    bench.wait_for_start();
    let saved = checkpoint(&data, &job);
    assert_eq!(saved["job"]["items"][0]["state"], "running");
    assert_eq!(saved["schema_version"], 1);
}

#[test]
fn nothing_is_replaced_if_it_cannot_be_written_down() {
    for is_cut in [true, false] {
        for before_start in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let data = dir.path().join("data");
            let (album, files) = album(dir.path(), &["a.mp4", "b.mp4"]);
            let original = fs::read(&files[1]).unwrap();
            let bench = Bench::open(&data, &album);
            bench.notices();
            let first = bench.cut(&files[0], json!({ "mode": "sibling" }));
            let job = if is_cut {
                bench.cut(&files[1], replace_with_cut())
            } else {
                bench.convert(&[&files[1]], replace())
            };
            bench.wait_for_start();
            let fault = || inject(&checkpoint_path(&data, &job), Fault::Fails);
            let early = before_start.then(fault);
            bench.release();
            bench.wait_for_end(&first);
            let _late = if before_start {
                None
            } else {
                bench.wait_for_start();
                let late = fault();
                bench.release();
                Some(late)
            };
            let status = bench.wait_for_end(&job);
            assert_eq!(status["items"][0]["state"], "failed", "{status}");
            assert_eq!(status["items"][0]["error"], "jobs.saveFailed");
            assert_eq!(fs::read(&files[1]).unwrap(), original);
            assert_eq!(hidden(&album), [""; 0]);
            drop(early);
        }
    }
}

/// With names as the real engine makes them, which are never repeated.
#[test]
fn the_leftovers_of_an_interrupted_cut_are_deleted_and_no_others() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let (album, files) = album(dir.path(), &["a.mp4"]);
    let before = Bench::open(&data, &album);
    let job = before.cut(&files[0], json!({ "mode": "sibling" }));
    before.wait_for_start();
    let ours = album.join(format!(
        "{TRIM_TEMP_PREFIX}{job}-0-20261225083000-4242-0-1.mkv"
    ));
    let other = album.join(format!("{TRIM_TEMP_PREFIX}job-20200101000000-1-0-x.mkv"));
    fs::write(&ours, b"half").unwrap();
    fs::write(&other, b"half").unwrap();
    let after = Bench::open(&data, &album);
    after.wait_for_start();
    assert!(!ours.exists());
    assert!(other.exists());
}

/// The album of a job that was interrupted, somewhere else for now.
struct Unplugged {
    /// Stays as it was, as if it had been killed.
    _before: Bench,
    dir: tempfile::TempDir,
    data: PathBuf,
    album: PathBuf,
    job: String,
}

impl Unplugged {
    fn new(names: &[&str], start: impl FnOnce(&Bench, &[PathBuf]) -> String) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let (album, files) = album(dir.path(), names);
        let before = Bench::open(&data, &album);
        let job = start(&before, &files);
        let deadline = Instant::now() + TIMEOUT;
        while checkpoint(&data, &job)["job"]["items"][0]["state"] == "pending" {
            assert!(Instant::now() < deadline, "nothing started");
            std::thread::sleep(Duration::from_millis(5));
        }
        let this = Self {
            _before: before,
            dir,
            data,
            album,
            job,
        };
        this.unplug();
        this
    }

    fn unplug(&self) {
        fs::rename(&self.album, self.dir.path().join("away")).unwrap();
    }

    fn plug_in(&self) {
        fs::rename(self.dir.path().join("away"), &self.album).unwrap();
    }
}

/// It takes the place of its video, and the app dies before writing it down.
fn cut_and_die(bench: &Bench, files: &[PathBuf]) -> String {
    let job = bench.cut(&files[0], replace_with_cut());
    bench.wait_for_start();
    let request = serde_json::from_value(cut_request(&files[0], replace_with_cut())).unwrap();
    let backups = files[0].with_file_name(".quick-media-organizer/backups");
    PreparedCut::fake(&request, b"cut", "mp4", &backups, "")
        .publish()
        .unwrap();
    job
}

#[test]
fn a_job_waits_for_its_disk_and_the_others_do_not_wait_for_it() {
    let away = Unplugged::new(&["a.mp4"], cut_and_die);
    let saved = fs::read(checkpoint_path(&away.data, &away.job)).unwrap();
    let after = Bench::new(&away.data);
    let status = after.job(&away.job);
    assert_eq!(status["waiting_for"], json!(away.album));
    assert_eq!(
        (&status["running"], &status["queued"]),
        (&json!(true), &json!(true))
    );
    let kept = fs::read(checkpoint_path(&away.data, &away.job)).unwrap();
    assert!(kept == saved, "it was not touched");

    let (other, files) = album(&away.dir.path().join("2"), &["x.jpg"]);
    after.open_album(&other);
    let next = after.convert(&[&files[0]], subfolder());
    assert_eq!(after.wait_for_start(), "x.jpg");
    after.finish(&next);

    let args = json!({ "jobId": away.job });
    assert_eq!(
        after.error("retry_batch_job", args.clone()),
        "jobs.folderAway"
    );
    away.plug_in();
    after.ok("retry_batch_job", args);
    let status = after.run_to_the_end(&away.job);
    assert_eq!(status["items"][0]["state"], "done", "{status}");
    assert_eq!(status["waiting_for"], Value::Null);
    after.open_album(&away.album);
    after.finalize(&away.job);
    assert_eq!(after.ok("undo_last", json!({}))["success"], true);
    let restored = fs::read_to_string(away.album.join("a.mp4")).unwrap();
    assert!(restored.starts_with("the original"));
}

#[test]
fn a_job_that_waited_goes_on_when_the_app_opens_with_its_disk() {
    let away = Unplugged::new(&["a.jpg"], |bench, files| {
        bench.convert(&[&files[0]], replace())
    });
    drop(Bench::new(&away.data));
    away.plug_in();
    let after = Bench::new(&away.data);
    assert_eq!(after.run_to_the_end(&away.job)["done"], 1);
}

/// The disk is there, so it is known that the photo is not.
#[test]
fn a_file_that_no_longer_exists_is_not_waited_for() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let (album, files) = album(dir.path(), &["a.jpg", "b.jpg"]);
    let before = Bench::open(&data, &album);
    let job = before.convert(&[&files[0]], subfolder());
    before.wait_for_start();
    fs::remove_file(&files[0]).unwrap();
    let after = Bench::new(&data);
    let status = after.run_to_the_end(&job);
    assert_eq!(status["items"][0]["state"], "failed");
    assert_eq!(status["waiting_for"], Value::Null);
}

/// Another card with the same folders took its letter.
#[test]
fn the_same_folder_of_another_disk_is_not_the_one_of_the_job() {
    let away = Unplugged::new(&["a.jpg"], |bench, files| {
        bench.convert(&[&files[0]], subfolder())
    });
    away.plug_in();
    let path = checkpoint_path(&away.data, &away.job);
    let mut saved = read_json(&path);
    let folders = saved["folders"].as_array_mut().unwrap();
    if folders
        .iter()
        .all(|one| one["identity"]["volume"].is_null())
    {
        return; // Only Windows says which disk it is.
    }
    for folder in folders {
        folder["identity"]["volume"] = json!(1);
    }
    fs::write(&path, saved.to_string()).unwrap();
    let after = Bench::new(&away.data);
    assert_eq!(after.job(&away.job)["waiting_for"], json!(away.album));
}

#[test]
fn a_job_that_waits_can_be_discarded_without_losing_what_was_done() {
    // Written down, or only on the disk that is not there.
    for is_known in [true, false] {
        let away = Unplugged::new(&["a.mp4", "b.jpg", "c.jpg"], |bench, files| {
            if !is_known {
                return cut_and_die(bench, files);
            }
            let settings = json!({
                "output": replace(), "skip_if_savings_below_pct": null, "concurrency": 1,
            });
            let args = json!({ "paths": &files[1..], "settings": settings });
            let job = id_of(&bench.ok("start_batch_job", args));
            bench.wait_for_start();
            bench.release();
            assert_eq!(bench.wait_for_start(), "c.jpg");
            job
        });
        let after = Bench::new(&away.data);
        after.ok("cancel_batch_job", json!({ "jobId": away.job }));
        let status = after.job(&away.job);
        assert_eq!(
            (&status["running"], &status["cancelled"]),
            (&json!(false), &json!(true))
        );
        let args = json!({ "jobId": away.job });
        assert_eq!(after.error("finalize_batch_job", args), "jobs.folderAway");
        // It is not one more thing to wait for.
        let listed = after.ok("list_workspaces", json!({}));
        let locks = after.app.app.state::<crate::batch::JobQueue>();
        let id = serde_json::from_value(listed[0]["id"].clone()).unwrap();
        assert!(!locks.is_busy(&id));

        // Either now or after a restart.
        away.plug_in();
        let after = if is_known {
            after
        } else {
            Bench::new(&away.data)
        };
        after.open_album(&away.album);
        after.finalize(&away.job);
        let status = after.job(&away.job);
        assert_eq!(
            (&status["running"], &status["done"]),
            (&json!(false), &json!(1))
        );
        assert_eq!(after.ok("undo_last", json!({}))["success"], true);
        assert_eq!(names(&away.album), ["a.mp4", "b.jpg", "c.jpg"]);
        assert_eq!(hidden(&away.album), [""; 0]);
        for name in names(&away.album) {
            let content = fs::read_to_string(away.album.join(&name)).unwrap();
            assert!(content.starts_with("the original"), "{name}");
        }
        assert!(!checkpoint_path(&away.data, &away.job).exists());
    }
}

#[test]
fn a_disk_that_goes_away_halfway_does_not_end_the_job() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let (album, files) = album(dir.path(), &["a.jpg", "b.jpg"]);
    let bench = Bench::open(&data, &album);
    let settings = json!({
        "output": replace(), "skip_if_savings_below_pct": null, "concurrency": 1,
    });
    let args = json!({ "paths": files, "settings": settings });
    let job = id_of(&bench.ok("start_batch_job", args));
    bench.wait_for_start();
    let away = dir.path().join("away");
    fs::rename(&album, &away).unwrap();
    bench.release();
    let deadline = Instant::now() + TIMEOUT;
    while bench.job(&job)["waiting_for"].is_null() {
        assert!(Instant::now() < deadline, "{}", bench.job(&job));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(bench.job(&job)["failed"], 0);
    assert_eq!(bench.job(&job)["running"], true);

    fs::rename(&away, &album).unwrap();
    bench.ok("retry_batch_job", json!({ "jobId": job }));
    assert_eq!(bench.run_to_the_end(&job)["done"], 2);
}

/// Turning on, or a server that does not answer.
#[test]
fn a_disk_that_takes_long_to_answer_holds_nobody_up() {
    let away = Unplugged::new(&["a.jpg"], |bench, files| {
        bench.convert(&[&files[0]], subfolder())
    });
    away.plug_in();
    crate::batch::reach::slow::inject(&away.album, Duration::from_secs(5));
    let start = Instant::now();
    let after = Bench::new(&away.data);
    assert!(start.elapsed() < Duration::from_secs(5));
    assert_eq!(after.job(&away.job)["waiting_for"], json!(away.album));
    // On its own, once it answers.
    assert_eq!(after.wait_for_start(), "a.jpg");
}

#[test]
fn a_checkpoint_of_a_newer_version_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let (album, files) = album(dir.path(), &["a.jpg"]);
    let before = Bench::open(&data, &album);
    let job = before.convert(&[&files[0]], subfolder());
    before.wait_for_start();
    let path = checkpoint_path(&data, &job);
    let mut newer = read_json(&path);
    newer["schema_version"] = json!(99);
    newer["future"] = json!("only copy of something");
    fs::write(&path, newer.to_string()).unwrap();

    let after = Bench::open(&data, &album);
    assert_eq!(after.ok("list_jobs", json!({})), json!([]));
    assert_eq!(read_json(&path), newer);
    assert_eq!(after.notices(), ["jobs.newerVersion"]);
}

#[test]
fn a_damaged_checkpoint_is_kept_aside_and_the_user_knows() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    fs::create_dir_all(data.join("jobs")).unwrap();
    fs::create_dir_all(data.join("batch-jobs")).unwrap();
    fs::write(data.join("jobs/job-1.json"), "{ half").unwrap();
    fs::write(data.join("batch-jobs/active.json"), "{ old").unwrap();
    let mut previous: Value = serde_json::from_str(LEGACY).unwrap();
    previous["job"]["finalized"] = json!(true);
    fs::write(
        data.join("batch-jobs/active.previous.json"),
        previous.to_string(),
    )
    .unwrap();

    let after = Bench::new(&data);
    assert_eq!(after.notices(), ["jobs.checkpointCorrupt"; 2]);
    let read = |name: &str| fs::read_to_string(data.join(name)).unwrap();
    assert_eq!(read("jobs/job-1.json.corrupt"), "{ half");
    assert_eq!(read("batch-jobs/active.json.corrupt"), "{ old");
    assert_eq!(Bench::new(&data).notices(), [""; 0], "said once");
}

#[test]
fn the_user_knows_when_a_job_cannot_be_saved() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let (album, files) = album(dir.path(), &["a.jpg", "b.jpg"]);
    let bench = Bench::open(&data, &album);
    bench.notices();
    let first = bench.convert(&[&files[0]], subfolder());
    let job = bench.convert(&[&files[1]], subfolder());
    bench.wait_for_start();
    let _fault = inject(&checkpoint_path(&data, &job), Fault::Fails);
    let (sender, seen) = channel();
    let storage = bench.app.app.state::<Arc<crate::storage::Storage>>();
    storage.notices.connect(move |notice| {
        let _ = sender.send(notice.key.clone());
    });
    bench.finish(&first);
    bench.wait_for_start();
    bench.release();
    // Nothing of the user is at stake, so it goes on.
    assert_eq!(bench.wait_for_end(&job)["done"], 1);
    assert_eq!(seen.try_iter().collect::<Vec<_>>(), ["jobs.saveFailed"]);
}

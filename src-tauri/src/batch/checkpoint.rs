//! What each job needs to go on after the app is closed, on disk.
//!
//! One file per job, in `jobs/`. The runner owns execution. This module only
//! records enough to resume pending files without replanning output names or
//! losing replacement backups needed by undo.
//!
//! They follow the rules of [`json`]: one from a newer version of the app is
//! neither run nor touched, and one that is damaged is moved aside, because it
//! may name the only backups. The user is told of both.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};

use super::cutting::{self, Resume};
use super::reach::{Folders, KnownFolder};
use super::runner::{self, Interrupted, ItemPlan, PlannedItem};
use super::{
    BatchItemState, BatchItemStatus, BatchJobStatus, BatchReplacement, BatchSettings, JobKind,
};
use crate::cut::{CutError, Publication};
use crate::fs_util::{is_open_elsewhere, while_held};
use crate::path_util::BATCH_TEMP_PREFIX;
use crate::storage::json::{self, Parsed};
use crate::storage::Notices;

// Keys of messages.
pub const SAVE_FAILED: &str = "jobs.saveFailed";
const NEWER_VERSION: &str = "jobs.newerVersion";
const CORRUPT: &str = "jobs.checkpointCorrupt";

const CHECKPOINT_DIR: &str = "jobs";
/// Until 0.2.0 there was a single job, in the first of these that is valid.
const LEGACY_DIR: &str = "batch-jobs";
/// The third one is a draft, and may be half written.
const LEGACY_FILES: [&str; 3] = ["active.json", "active.previous.json", "active.next.json"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchCheckpoint {
    /// 0 in those from before 0.3.0, which do not say what was being done.
    #[serde(default)]
    schema_version: u32,
    /// Discarded, but still to be recorded, if it is `cancelled` and `running`.
    pub job: BatchJobStatus,
    /// Of a conversion. Cuts have theirs in the plan.
    pub settings: BatchSettings,
    /// Kept index-aligned with `job.items`. Terminal items retain their plan
    /// so the checkpoint remains a complete audit record.
    pub plans: Vec<Option<ItemPlan>>,
    /// Place in the queue.
    #[serde(default)]
    pub sequence: u64,
    /// By item: results that were about to get their names.
    #[serde(default)]
    pub publishing: BTreeMap<usize, Publication>,
    /// Where the files are.
    #[serde(default)]
    folders: Vec<KnownFolder>,
}

impl BatchCheckpoint {
    pub fn new(job: BatchJobStatus, settings: BatchSettings, planned: &[PlannedItem]) -> Self {
        let plans: Vec<_> = planned.iter().map(|item| item.plan.clone()).collect();
        Self {
            schema_version: json::SCHEMA_VERSION,
            job,
            settings,
            folders: Folders::of(plans.iter().flatten(), &[]).remember(),
            plans,
            sequence: 0,
            publishing: BTreeMap::new(),
        }
    }

    /// Those of the items that `is_needed` chooses.
    pub fn folders(&self, is_needed: impl Fn(BatchItemState) -> bool) -> Folders {
        let items = self.job.items.iter().zip(&self.plans);
        let plans = items.filter(|(item, _)| is_needed(item.state));
        Folders::of(plans.filter_map(|(_, plan)| plan.as_ref()), &self.folders)
    }

    pub fn folders_of(&self, item: usize) -> Folders {
        let plan = self.plans.get(item).and_then(Option::as_ref);
        Folders::of(plan, &self.folders)
    }

    /// Whether only the disk can tell how far some item got.
    pub fn may_be_halfway(&self) -> bool {
        let is_old = self.schema_version == 0;
        let mut items = self.job.items.iter().zip(&self.plans);
        items.any(|(item, plan)| match item.state {
            BatchItemState::Running => true,
            BatchItemState::Pending => {
                is_old && plan.as_ref().is_some_and(ItemPlan::replaces_files)
            }
            _ => false,
        })
    }

    /// Converts a process-interrupted checkpoint back into runner input.
    /// Completed, skipped and failed files stay terminal. Only pending or
    /// formerly-running files receive a plan.
    ///
    /// Their folders have to be there: a file that is not found is taken for
    /// one that no longer exists.
    pub fn prepare_resume(&mut self) -> Vec<PlannedItem> {
        self.schema_version = json::SCHEMA_VERSION;
        let publishing = std::mem::take(&mut self.publishing);
        self.job.waiting_for = None;
        self.job.running = true;
        self.job.queued = true;
        self.job.cancelled = false;
        self.job.finished_at = None;

        let plans = &self.plans;
        let replacements = &mut self.job.replacements;
        let planned: Vec<PlannedItem> = self
            .job
            .items
            .iter_mut()
            .enumerate()
            .map(|(index, status)| {
                let plan = if status.state.is_over() {
                    None
                } else {
                    let plan = plans.get(index).and_then(Option::as_ref);
                    take_up_again(status, plan, publishing.get(&index), replacements)
                };
                PlannedItem {
                    status: status.clone(),
                    plan,
                }
            })
            .collect();
        // If the app dies again, what it leaves has the names of these.
        for (saved, item) in self.plans.iter_mut().zip(&planned) {
            if item.plan.is_some() {
                saved.clone_from(&item.plan);
            }
        }
        planned
    }
}

/// Decides how an item that did not get to the end goes on. The app may have
/// died right after replacing a file and before writing it down: doing it
/// again would lose the original, so that is found out first. Also for the
/// pending ones: 0.2.0 did not say when it started with them.
fn take_up_again(
    status: &mut BatchItemStatus,
    plan: Option<&ItemPlan>,
    result: Option<&Publication>,
    replacements: &mut Vec<BatchReplacement>,
) -> Option<ItemPlan> {
    status.progress = 0.0;
    status.error = None;
    let size_before = status.size_before;
    let mut fail = |reason: &str| {
        status.state = BatchItemState::Failed;
        status.error = Some(reason.to_string());
        None
    };
    let Some(plan) = plan else {
        return fail("The saved resume plan is missing.");
    };
    let source = match plan {
        ItemPlan::Encode(plan) => plan.input.to_string_lossy(),
        ItemPlan::Cut(plan) => plan.request.source.as_str().into(),
    };
    let recorded = replacements
        .iter()
        .find(|done| done.original_path == source)
        .cloned();
    let changed = || CutError::SourceChanged.message_key().unwrap_or_default();
    let finished = match (plan, recorded) {
        (_, Some(done)) => Some((PathBuf::from(done.converted_path), Vec::new())),
        (ItemPlan::Cut(plan), None) => match cutting::resume(plan, result) {
            Resume::StartOver => None,
            Resume::Published(output) => Some((output, Vec::new())),
            Resume::Finished(done) => Some((PathBuf::from(&done.converted_path), vec![done])),
            Resume::SourceChanged => return fail(changed()),
        },
        (ItemPlan::Encode(plan), None) => {
            let state = runner::take_up_again(plan, size_before, result);
            let _ = while_held(is_open_elsewhere, || fs::remove_file(&plan.temp_output));
            match state {
                Interrupted::StartOver => None,
                Interrupted::Finished {
                    output,
                    replacements,
                } => Some((output, replacements)),
                Interrupted::SourceChanged => return fail(changed()),
            }
        }
    };
    let Some((output, replaced)) = finished else {
        status.state = BatchItemState::Pending;
        return Some(with_new_temporary(plan));
    };
    status.state = BatchItemState::Done;
    status.progress = 1.0;
    status.size_after = fs::metadata(&output).map(|file| file.len()).ok();
    status.output_path = Some(output.to_string_lossy().into_owned());
    replacements.extend(replaced);
    None
}

/// The encoder of the last run may still hold the old one.
fn with_new_temporary(plan: &ItemPlan) -> ItemPlan {
    let mut plan = plan.clone();
    if let ItemPlan::Encode(plan) = &mut plan {
        let name = plan.temp_output.file_name().unwrap_or_default();
        let name = name.to_string_lossy();
        let stamp = chrono::Local::now().format("%Y%m%d%H%M%S%f");
        let rest = name.strip_prefix(BATCH_TEMP_PREFIX).unwrap_or(&name);
        let name = format!("{BATCH_TEMP_PREFIX}{stamp}-{rest}");
        plan.temp_output.set_file_name(name);
    }
    plan
}

/// All the checkpoints. There is one of these for the whole app.
pub struct CheckpointStore {
    directory: PathBuf,
    legacy: PathBuf,
    /// Jobs that are over. A late update must not bring one back.
    closed: Mutex<HashSet<String>>,
}

impl CheckpointStore {
    pub fn new(app_data_dir: &Path) -> Self {
        Self {
            directory: app_data_dir.join(CHECKPOINT_DIR),
            legacy: app_data_dir.join(LEGACY_DIR),
            closed: Mutex::default(),
        }
    }

    pub fn save(&self, checkpoint: &BatchCheckpoint) -> Result<(), String> {
        let closed = self.closed();
        if closed.contains(&checkpoint.job.job_id) {
            return Ok(());
        }
        self.write(checkpoint)
    }

    fn write(&self, checkpoint: &BatchCheckpoint) -> Result<(), String> {
        serde_json::to_vec(checkpoint)
            .map_err(|error| error.to_string())
            .and_then(|content| {
                json::write_atomically(&self.path(&checkpoint.job.job_id), &content)
            })
            .map_err(|error| {
                eprintln!("[QMO][batch] Could not save the job: {error}");
                SAVE_FAILED.to_string()
            })
    }

    /// One that is not over, as it was last saved.
    pub fn read(&self, job_id: &str) -> Option<BatchCheckpoint> {
        read_quietly(&self.path(job_id))
    }

    /// Every job that is not over, in the order of the queue.
    pub fn load(&self, notices: &Notices) -> Vec<BatchCheckpoint> {
        if let Err(error) = self.import_legacy(notices) {
            eprintln!("[QMO][batch] Could not import the job of an older version: {error}");
            notices.add(SAVE_FAILED, &[("detail", error)]);
        }
        let mut found: Vec<BatchCheckpoint> = fs::read_dir(&self.directory)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "json")
            })
            .filter_map(|path| read(&path, notices))
            .collect();
        found.sort_by(|a, b| (a.sequence, &a.job.started_at).cmp(&(b.sequence, &b.job.started_at)));
        let (over, pending) = found.into_iter().partition(|one| one.job.finalized);
        let over: Vec<BatchCheckpoint> = over;
        for one in over {
            let _ = fs::remove_file(self.path(&one.job.job_id));
        }
        pending
    }

    /// Forgets a job whose result is recorded elsewhere.
    pub fn close(&self, job_id: &str) -> Result<(), String> {
        let mut closed = self.closed();
        closed.insert(job_id.to_string());
        let path = self.path(job_id);
        match fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                // Something holds the file: at least it must not be taken for
                // a job that still has to be recorded.
                let Some(mut checkpoint) = read_quietly(&path) else {
                    return Err(format!("Could not remove the job: {error}"));
                };
                checkpoint.job.finalized = true;
                self.write(&checkpoint)
            }
            _ => Ok(()),
        }
    }

    /// The old file is only deleted once the new one reads back the same.
    fn import_legacy(&self, notices: &Notices) -> Result<(), String> {
        let files = LEGACY_FILES.map(|name| self.legacy.join(name));
        let mut newest = None;
        for path in &files[..2] {
            let found = read(path, notices);
            // Neither used nor set aside. The older one is not to be trusted
            // without knowing what this one says.
            if found.is_none() && path.exists() {
                return Ok(());
            }
            newest = newest.or(found);
        }
        let Some(checkpoint) = newest else {
            return Ok(());
        };
        if !checkpoint.job.finalized {
            self.write(&checkpoint)?;
            let copy = self.read(&checkpoint.job.job_id);
            let same = copy.is_some_and(|copy| {
                serde_json::to_value(copy).ok() == serde_json::to_value(&checkpoint).ok()
            });
            if !same {
                return Err("the copy is not the same".into());
            }
        }
        for path in files.iter().filter(|path| path.exists()) {
            fs::remove_file(path).map_err(|error| error.to_string())?;
        }
        let _ = fs::remove_dir(&self.legacy);
        Ok(())
    }

    fn path(&self, job_id: &str) -> PathBuf {
        // They are ours, but come from a file.
        let safe = |c: char| c.is_ascii_alphanumeric() || c == '-';
        let name: String = job_id.chars().filter(|c| safe(*c)).collect();
        self.directory.join(format!("{name}.json"))
    }

    fn closed(&self) -> MutexGuard<'_, HashSet<String>> {
        self.closed.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn read(path: &Path, notices: &Notices) -> Option<BatchCheckpoint> {
    let tell = |key: &str, path: &Path| {
        notices.add(key, &[("path", path.display().to_string())]);
        None
    };
    let content = match json::read_bytes(path) {
        Ok(content) => content?,
        Err(key) => return tell(&key, path),
    };
    match json::parse::<BatchCheckpoint>(&content) {
        Parsed::Ready(mut checkpoint) => {
            // Older versions only had them here.
            if checkpoint.job.kind == JobKind::Convert && checkpoint.job.settings.is_none() {
                checkpoint.job.settings = Some(checkpoint.settings.clone());
            }
            Some(checkpoint)
        }
        Parsed::Newer => tell(NEWER_VERSION, path),
        Parsed::Corrupt => {
            let kept = json::set_aside(path);
            tell(CORRUPT, kept.as_deref().unwrap_or(path))
        }
    }
}

/// For one that was already loaded or written by this run.
fn read_quietly(path: &Path) -> Option<BatchCheckpoint> {
    match json::parse(&json::read_bytes(path).ok()??) {
        Parsed::Ready(checkpoint) => Some(checkpoint),
        Parsed::Newer | Parsed::Corrupt => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::batch::runner::{new_job_status, EncodePlan};
    use crate::batch::video_backend::VideoEncodeAttempt;
    use crate::batch::{AudioMode, BatchMediaType, VideoBackend};

    fn status(id: &str, state: BatchItemState) -> BatchItemStatus {
        BatchItemStatus {
            state,
            progress: 0.5,
            error: Some("old process ended".into()),
            ..BatchItemStatus::new(id, BatchMediaType::Video, 100)
        }
    }

    fn plan(path: &str) -> ItemPlan {
        ItemPlan::Encode(Box::new(EncodePlan {
            input: PathBuf::from(path),
            temp_output: PathBuf::from(format!("{path}.tmp.mp4")),
            final_output: PathBuf::from(format!("{path}.out.mp4")),
            attempts: vec![VideoEncodeAttempt {
                backend: VideoBackend::Software,
                audio: AudioMode::Aac,
                input_flags: vec![],
                output_flags: vec![],
            }],
            resolved_backend: Some(VideoBackend::Software),
            media_type: BatchMediaType::Video,
            replace_original: false,
            backup: false,
            overwritten_target: None,
            input_file: None,
            overwritten_file: None,
        }))
    }

    /// Written by 0.2.0 in the middle of a job.
    const LEGACY: &str = include_str!("fixtures/v0.2.0-active.json");

    fn legacy_dir(data: &Path) -> PathBuf {
        let legacy = data.join(LEGACY_DIR);
        fs::create_dir_all(&legacy).unwrap();
        legacy
    }

    #[test]
    fn a_job_that_0_2_0_left_halfway_goes_on() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = legacy_dir(dir.path());
        // The newest generation did not survive the crash.
        fs::write(legacy.join("active.json"), "{ broken").unwrap();
        let album = dir.path().join("album");
        fs::create_dir_all(&album).unwrap();
        for name in ["b.jpg", "c.jpg"] {
            fs::write(album.join(name), [0; 1000]).unwrap();
        }
        let path = album.to_string_lossy().replace('\\', "\\\\");
        let separator = std::path::MAIN_SEPARATOR_STR.replace('\\', "\\\\");
        let checkpoint = LEGACY
            .replace("C:\\\\album\\\\", &format!("{path}{separator}"))
            .replace("C:\\\\album", &path);
        fs::write(legacy.join("active.previous.json"), checkpoint).unwrap();
        let store = CheckpointStore::new(dir.path());

        let mut loaded = store.load(&Notices::default());

        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].job.workspace_id, None);
        assert!(loaded[0].job.settings.is_some(), "it can be tried again");
        let planned = loaded[0].prepare_resume();
        let states: Vec<_> = planned.iter().map(|item| item.status.state).collect();
        assert_eq!(
            states,
            [
                BatchItemState::Done,
                BatchItemState::Pending,
                BatchItemState::Pending
            ]
        );
        let output = &planned[1].plan.as_ref().unwrap().encode().final_output;
        assert!(output.ends_with("b.jpg"));
        // Whoever was writing to the old one may not have stopped.
        let temporary = &planned[1].plan.as_ref().unwrap().encode().temp_output;
        assert_ne!(temporary.file_name().unwrap(), ".qmo-tmp-1-b.jpg");
        assert_eq!(loaded[0].job.replacements.len(), 1);
        let left: Vec<_> = fs::read_dir(&legacy)
            .unwrap()
            .map(|file| file.unwrap().file_name())
            .collect();
        assert_eq!(left, ["active.json.corrupt"]);
        assert_eq!(
            store.load(&Notices::default()).len(),
            1,
            "it is in its new place"
        );
    }

    #[test]
    fn the_old_file_stays_if_it_cannot_be_copied() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = legacy_dir(dir.path());
        fs::write(legacy.join("active.json"), LEGACY).unwrap();
        fs::write(dir.path().join(CHECKPOINT_DIR), b"not a folder").unwrap();
        CheckpointStore::new(dir.path()).load(&Notices::default());
        assert_eq!(
            fs::read_to_string(legacy.join("active.json")).unwrap(),
            LEGACY
        );
    }

    fn checkpoint(id: &str, sequence: u64) -> BatchCheckpoint {
        let job = new_job_status(id.into(), vec![], None, false);
        BatchCheckpoint {
            sequence,
            ..BatchCheckpoint::new(job, BatchSettings::default(), &[])
        }
    }

    #[test]
    fn jobs_come_back_in_their_order_until_they_are_closed() {
        let dir = tempfile::tempdir().unwrap();
        let store = CheckpointStore::new(dir.path());
        for one in [checkpoint("b", 2), checkpoint("c", 3), checkpoint("a", 1)] {
            store.save(&one).unwrap();
        }
        fs::write(dir.path().join(CHECKPOINT_DIR).join("d.json"), "{").unwrap();
        store.close("b").unwrap();
        // The last update of its runner arrives late.
        store.save(&checkpoint("b", 2)).unwrap();

        let ids: Vec<String> = CheckpointStore::new(dir.path())
            .load(&Notices::default())
            .into_iter()
            .map(|one| one.job.job_id)
            .collect();
        assert_eq!(ids, ["a", "c"]);
        let damaged = dir.path().join(CHECKPOINT_DIR).join("d.json.corrupt");
        assert_eq!(fs::read(damaged).unwrap(), b"{");
    }

    #[test]
    fn resume_only_requeues_pending_and_running_items() {
        let mut job = new_job_status(
            "resume".into(),
            vec![
                status("done.mov", BatchItemState::Done),
                status("running.mov", BatchItemState::Running),
                status("pending.mov", BatchItemState::Pending),
            ],
            None,
            false,
        );
        job.done = 1;
        let mut checkpoint = BatchCheckpoint {
            plans: vec![None, Some(plan("running.mov")), Some(plan("pending.mov"))],
            ..BatchCheckpoint::new(job, BatchSettings::default(), &[])
        };

        let planned = checkpoint.prepare_resume();

        assert!(planned[0].plan.is_none());
        assert_eq!(planned[0].status.state, BatchItemState::Done);
        assert_eq!(planned[1].status.state, BatchItemState::Pending);
        assert_eq!(planned[2].status.state, BatchItemState::Pending);
        assert!(planned[1].status.error.is_none());
    }

    #[test]
    fn a_truncated_checkpoint_fails_the_unplanned_item_instead_of_losing_it() {
        let job = new_job_status(
            "truncated".into(),
            vec![status("pending.mov", BatchItemState::Pending)],
            None,
            false,
        );
        let mut checkpoint = BatchCheckpoint::new(job, BatchSettings::default(), &[]);

        let planned = checkpoint.prepare_resume();

        assert_eq!(planned.len(), 1);
        assert_eq!(planned[0].status.state, BatchItemState::Failed);
        assert!(planned[0].status.error.is_some());
    }

    /// The app died after swapping the files and before writing it down.
    #[test]
    fn a_file_that_was_already_replaced_is_not_converted_again() {
        let dir = tempfile::tempdir().unwrap();
        let photo = dir.path().join("a.jpg");
        fs::write(&photo, b"the original photo").unwrap();
        let settings = BatchSettings {
            output: crate::batch::OutputMode::ReplaceOriginal {
                backup: true,
                confirmed: true,
            },
            ..BatchSettings::default()
        };
        let paths = [photo.to_string_lossy().to_string()];
        let mut planned = runner::plan_items(&paths, &settings);
        planned[0].status.state = BatchItemState::Running;
        let backup = runner::backup_path_for(&photo);
        crate::fs_util::copy_file_preserve(&photo, &backup).unwrap();
        fs::write(&photo, b"converted").unwrap();
        let statuses = vec![planned[0].status.clone()];
        let job = new_job_status("job".into(), statuses, None, true);
        let mut checkpoint = BatchCheckpoint::new(job, settings, &planned);

        let resumed = checkpoint.prepare_resume();

        assert!(resumed[0].plan.is_none());
        assert_eq!(resumed[0].status.state, BatchItemState::Done);
        assert_eq!(checkpoint.job.replacements.len(), 1);
        assert_eq!(
            checkpoint.job.replacements[0].backup_path,
            backup.to_string_lossy()
        );

        // It died one step before: the original is hidden, and has to return.
        checkpoint.job.replacements.clear();
        checkpoint.job.items[0].state = BatchItemState::Running;
        fs::remove_file(&photo).unwrap();
        let resumed = checkpoint.prepare_resume();
        assert!(resumed[0].plan.is_some());
        assert_eq!(fs::read(&photo).unwrap(), b"the original photo");
        fs::write(&photo, b"converted").unwrap();

        // Without that backup, nothing is known about this file.
        assert!(!backup.exists(), "it was put back");
        checkpoint.job.replacements.clear();
        checkpoint.job.items[0].state = BatchItemState::Running;
        let resumed = checkpoint.prepare_resume();
        assert!(resumed[0].plan.is_none());
        assert_eq!(resumed[0].status.state, BatchItemState::Failed);
        assert_eq!(fs::read(&photo).unwrap(), b"converted");
    }

    /// An antivirus looks at new files, and Windows deletes none that is open.
    #[cfg(windows)]
    #[test]
    fn what_was_half_written_goes_away_even_if_someone_is_reading_it() {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ_AND_WRITE: u32 = 3;

        let dir = tempfile::tempdir().unwrap();
        let video = dir.path().join("a.mov");
        fs::write(&video, b"the original").unwrap();
        let plan = plan(&video.to_string_lossy());
        let temporary = plan.encode().temp_output.clone();
        fs::write(&temporary, b"half").unwrap();
        let items = vec![status("a.mov", BatchItemState::Running)];
        let job = new_job_status("job".into(), items, None, false);
        let mut checkpoint = BatchCheckpoint {
            plans: vec![Some(plan)],
            ..BatchCheckpoint::new(job, BatchSettings::default(), &[])
        };
        let reader = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ_AND_WRITE)
            .open(&temporary)
            .unwrap();
        let reading = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(200));
            drop(reader);
        });

        checkpoint.prepare_resume();

        reading.join().unwrap();
        assert!(!temporary.exists());
    }

    /// The app died with the original hidden, and something else has the name
    /// that the result was going to have.
    #[test]
    fn a_file_that_took_the_name_is_not_taken_for_the_result() {
        for name in ["a".to_string(), "n".repeat(245)] {
            let dir = tempfile::tempdir().unwrap();
            let photo = dir.path().join(format!("{name}.png"));
            fs::write(&photo, b"the original photo").unwrap();
            let mut settings = BatchSettings {
                output: crate::batch::OutputMode::ReplaceOriginal {
                    backup: true,
                    confirmed: true,
                },
                ..BatchSettings::default()
            };
            settings.image.format = crate::batch::ImageFormat::Jpeg;
            let paths = [photo.to_string_lossy().to_string()];
            let mut planned = runner::plan_items(&paths, &settings);
            planned[0].status.state = BatchItemState::Running;
            let plan = planned[0].plan.as_ref().unwrap().encode().clone();
            let backup = runner::backup_path_for(&photo);
            crate::fs_util::copy_file_preserve(&photo, &backup).unwrap();
            fs::rename(&photo, runner::displaced_path_for(&photo)).unwrap();
            fs::write(&plan.temp_output, b"converted").unwrap();
            fs::write(&plan.final_output, b"theirs").unwrap();
            let statuses = vec![planned[0].status.clone()];
            let job = new_job_status("job".into(), statuses, None, true);
            let mut checkpoint = BatchCheckpoint::new(job, settings, &planned);

            let resumed = checkpoint.prepare_resume();

            assert!(resumed[0].plan.is_some(), "it starts over");
            assert_eq!(fs::read(&photo).unwrap(), b"the original photo");
            assert_eq!(fs::read(&plan.final_output).unwrap(), b"theirs");
            assert!(checkpoint.job.replacements.is_empty());
        }
    }
}

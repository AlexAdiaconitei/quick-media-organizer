//! What each job needs to go on after the app is closed, on disk.
//!
//! One file per job, in `jobs/`. The runner owns execution. This module only
//! records enough to resume pending files without replanning output names or
//! losing replacement backups needed by undo.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};

use super::cutting::{self, Resume};
use super::runner::{self, Interrupted, ItemPlan, PlannedItem};
use super::{BatchItemState, BatchItemStatus, BatchJobStatus, BatchReplacement, BatchSettings};
use crate::cut::CutError;
use crate::path_util::BATCH_TEMP_PREFIX;

const CHECKPOINT_DIR: &str = "jobs";
/// Until 0.2.0 there was a single job, in the first of these that is valid.
const LEGACY_DIR: &str = "batch-jobs";
const LEGACY_FILES: [&str; 3] = ["active.json", "active.previous.json", "active.next.json"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchCheckpoint {
    pub job: BatchJobStatus,
    /// Of a conversion. Cuts have theirs in the plan.
    pub settings: BatchSettings,
    /// Kept index-aligned with `job.items`. Terminal items retain their plan
    /// so the checkpoint remains a complete audit record.
    pub plans: Vec<Option<ItemPlan>>,
    /// Place in the queue.
    #[serde(default)]
    pub sequence: u64,
}

impl BatchCheckpoint {
    pub fn new(job: BatchJobStatus, settings: BatchSettings, planned: &[PlannedItem]) -> Self {
        Self {
            job,
            settings,
            plans: planned.iter().map(|item| item.plan.clone()).collect(),
            sequence: 0,
        }
    }

    /// Converts a process-interrupted checkpoint back into runner input.
    /// Completed, skipped and failed files stay terminal. Only pending or
    /// formerly-running files receive a plan.
    pub fn prepare_resume(&mut self) -> Vec<PlannedItem> {
        self.job.running = true;
        self.job.queued = true;
        self.job.cancelled = false;
        self.job.finished_at = None;

        let plans = &self.plans;
        let replacements = &mut self.job.replacements;
        self.job
            .items
            .iter_mut()
            .enumerate()
            .map(|(index, status)| {
                let was_running = status.state == BatchItemState::Running;
                let plan = if was_running || status.state == BatchItemState::Pending {
                    let plan = plans.get(index).and_then(Option::as_ref);
                    take_up_again(status, plan, was_running, replacements)
                } else {
                    None
                };
                PlannedItem {
                    status: status.clone(),
                    plan,
                }
            })
            .collect()
    }
}

/// Decides how an item that did not get to the end goes on. The app may have
/// died right after replacing a file and before writing it down: doing it
/// again would lose the original, so that is found out first.
fn take_up_again(
    status: &mut BatchItemStatus,
    plan: Option<&ItemPlan>,
    was_running: bool,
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
    let finished = match (plan, &recorded) {
        (_, Some(done)) => vec![done.clone()],
        (ItemPlan::Cut(plan), None) => match cutting::resume(plan) {
            Resume::StartOver => Vec::new(),
            Resume::Finished(done) => vec![done],
            Resume::SourceChanged => {
                return fail(CutError::SourceChanged.message_key().unwrap_or_default())
            }
        },
        (ItemPlan::Encode(plan), None) => {
            // One that never started cannot be halfway.
            let state = was_running.then(|| runner::take_up_again(plan, size_before));
            let _ = fs::remove_file(&plan.temp_output);
            match state {
                None | Some(Interrupted::StartOver) => Vec::new(),
                Some(Interrupted::Finished(done)) => done,
                Some(Interrupted::SourceChanged) => {
                    return fail(CutError::SourceChanged.message_key().unwrap_or_default())
                }
            }
        }
    };
    let Some(done) = finished.first() else {
        status.state = BatchItemState::Pending;
        return Some(with_new_temporary(plan));
    };
    status.state = BatchItemState::Done;
    status.progress = 1.0;
    status.size_after = fs::metadata(&done.converted_path)
        .map(|file| file.len())
        .ok();
    status.output_path = Some(done.converted_path.clone());
    if recorded.is_none() {
        replacements.extend(finished);
    }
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
        let content = serde_json::to_vec_pretty(checkpoint)
            .map_err(|error| format!("Could not serialize the job: {error}"))?;
        write_atomically(&self.path(&checkpoint.job.job_id), &content)
            .map_err(|error| format!("Could not save the job: {error}"))
    }

    /// Every job that is not over, in the order of the queue.
    pub fn load(&self) -> Vec<BatchCheckpoint> {
        if let Err(error) = self.import_legacy() {
            eprintln!("[QMO][batch] Could not import the job of an older version: {error}");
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
            .filter_map(|path| read(&path))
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
                let Some(mut checkpoint) = read(&path) else {
                    return Err(format!("Could not remove the job: {error}"));
                };
                checkpoint.job.finalized = true;
                self.write(&checkpoint)
            }
            _ => Ok(()),
        }
    }

    /// The old file is only deleted once the new one reads back the same.
    fn import_legacy(&self) -> Result<(), String> {
        let files = LEGACY_FILES.map(|name| self.legacy.join(name));
        // The third one is a draft, and may be half written.
        let Some(checkpoint) = files[..2].iter().find_map(|path| read(path)) else {
            return Ok(());
        };
        if !checkpoint.job.finalized {
            self.write(&checkpoint)?;
            let copy = read(&self.path(&checkpoint.job.job_id));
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

/// An unreadable one stays where it is: it may name the only backups.
fn read(path: &Path) -> Option<BatchCheckpoint> {
    let content = fs::read(path).ok()?;
    serde_json::from_slice(&content)
        .inspect_err(|error| eprintln!("[QMO][batch] {}: {error}", path.display()))
        .ok()
}

fn write_atomically(path: &Path, content: &[u8]) -> Result<(), String> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let draft = path.with_extension("tmp");
    fs::File::create(&draft)
        .and_then(|mut file| {
            file.write_all(content)?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&draft, path))
        .map_err(|error| error.to_string())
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
        let checkpoint = LEGACY.replace("C:\\\\album", &path);
        fs::write(legacy.join("active.previous.json"), checkpoint).unwrap();
        let store = CheckpointStore::new(dir.path());

        let mut loaded = store.load();

        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].job.workspace_id, None);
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
        assert!(!legacy.exists());
        assert_eq!(store.load().len(), 1, "it is in its new place");
    }

    #[test]
    fn the_old_file_stays_if_it_cannot_be_copied() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = legacy_dir(dir.path());
        fs::write(legacy.join("active.json"), LEGACY).unwrap();
        fs::write(dir.path().join(CHECKPOINT_DIR), b"not a folder").unwrap();
        CheckpointStore::new(dir.path()).load();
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
            .load()
            .into_iter()
            .map(|one| one.job.job_id)
            .collect();
        assert_eq!(ids, ["a", "c"]);
        assert!(dir.path().join(CHECKPOINT_DIR).join("d.json").exists());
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
            job,
            settings: BatchSettings::default(),
            sequence: 0,
            plans: vec![None, Some(plan("running.mov")), Some(plan("pending.mov"))],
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
        let mut checkpoint = BatchCheckpoint {
            job,
            settings: BatchSettings::default(),
            plans: vec![],
            sequence: 0,
        };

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

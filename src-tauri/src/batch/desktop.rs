//! Runs jobs inside the desktop app: start, resume after a restart and
//! record the result. The runner knows nothing about windows, checkpoints or
//! the files that others use; this module connects it to all of them.
//!
//! Events for the window:
//!
//! - `batch://item`: [`ItemUpdate`], when an item changes or advances.
//! - `batch://progress`: [`BatchProgressSummary`], when a job is added, starts
//!   or advances.
//! - `batch://done`: [`BatchJobStatus`], when a job ends in any way. The window
//!   answers with `finalize_batch_job`, which records it in the workspace. If
//!   it never does, the job is offered again after a restart.

use super::checkpoint::{BatchCheckpoint, CheckpointStore};
use super::cutting;
use super::queue::{unknown, Job, JobQueue};
use super::runner::{
    fail_job, new_job_status, plan_items_with_capabilities, run_job, BatchEvents, FfmpegEncoder,
    ItemPlan, MediaEncoder, PlannedItem,
};
use super::video_backend::resolve_video_encoding;
use super::{
    BatchItemState, BatchItemStatus, BatchJobStatus, BatchMediaType, BatchProgressSummary,
    BatchReplacement, BatchSettings, ImageFormat, ItemUpdate, JobKind, OutputMode,
};
use crate::app_paths;
use crate::capabilities::CapabilityStore;
use crate::cut::{CutDestination, CutRequest};
use crate::file_locks::{FileClaim, FileInUse, FileLocks, ItemClaims};
use crate::models::FrontendState;
use crate::state::SharedState;
use crate::storage::{Notice, WorkspaceId, UNFINISHED_JOBS};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use tauri::{AppHandle, Emitter, Manager, Runtime};

/// Finds ffmpeg, or says why it cannot.
pub struct EncoderSource(pub Box<FindEncoder>);
pub type FindEncoder = dyn Fn() -> Result<Arc<dyn MediaEncoder>, String> + Send + Sync;

impl EncoderSource {
    pub fn installed<R: Runtime>(app: &AppHandle<R>) -> Self {
        let app = app.clone();
        Self(Box::new(move || {
            let app = app.clone();
            let encoder = FfmpegEncoder::locate()?.with_backends(move || {
                let capabilities = app.state::<CapabilityStore>().get()?;
                Ok(capabilities.video_backends)
            });
            Ok(Arc::new(encoder))
        }))
    }
}

/// Shown when a job is refused, or an item skipped, because of [`FileLocks`].
pub const FILE_IN_USE: &str = "jobs.fileInUse";

/// Serialises adding and recording jobs, and keeps everyone out until those
/// interrupted by the last shutdown are back, with their files.
#[derive(Default)]
pub struct JobGate {
    restored: Mutex<bool>,
    opened: Condvar,
}

impl JobGate {
    /// Waits for the restore to finish and for any other holder to leave.
    pub fn enter(&self) -> MutexGuard<'_, bool> {
        let guard = self.restored.lock().unwrap_or_else(PoisonError::into_inner);
        self.opened
            .wait_while(guard, |restored| !*restored)
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub fn open(&self) {
        *self.restored.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.opened.notify_all();
    }
}

/// Opens the gate even if the restore panics: a lost job must not leave batch
/// conversion unusable.
struct OpenOnDrop<'a>(&'a JobGate);

impl Drop for OpenOnDrop<'_> {
    fn drop(&mut self) {
        self.0.open();
    }
}

fn contains_heic(paths: &[String]) -> bool {
    paths.iter().any(|path| {
        Path::new(path)
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| {
                extension.eq_ignore_ascii_case("heic") || extension.eq_ignore_ascii_case("heif")
            })
    })
}

fn requests_unavailable_avif_metadata(paths: &[String], settings: &BatchSettings) -> bool {
    settings.image.keep_metadata
        && settings.image.format == ImageFormat::Avif
        && paths.iter().any(|path| {
            crate::batch::ffmpeg_args::classify_path(Path::new(path)) == Some(BatchMediaType::Image)
        })
}

/// Forwards runner updates to the window, the disk and the locks.
struct WindowEvents<R: Runtime> {
    app: AppHandle<R>,
    job: Job,
    checkpoint: Mutex<BatchCheckpoint>,
}

impl<R: Runtime> WindowEvents<R> {
    fn save(&self) {
        let mut checkpoint = self
            .checkpoint
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        // Taken in here, so that an older one cannot be saved after it.
        checkpoint.job = self.job.snapshot();
        if let Err(error) = self.app.state::<CheckpointStore>().save(&checkpoint) {
            eprintln!("[QMO][batch] {error}");
        }
    }
}

impl<R: Runtime> BatchEvents for WindowEvents<R> {
    fn item(&self, item: &BatchItemStatus) {
        let (job_id, index, replaces_originals) = {
            let job = self.job.status();
            let index = job.items.iter().position(|other| other.id == item.id);
            (job.job_id.clone(), index, job.replaces_originals)
        };
        let is_over = !matches!(
            item.state,
            BatchItemState::Pending | BatchItemState::Running
        );
        if is_over {
            self.save();
            // A replaced file waits until the change can be undone.
            let is_kept = replaces_originals && item.state == BatchItemState::Done;
            match index {
                Some(index) if is_kept => {
                    let result = item.output_path.as_deref();
                    keep_result(&self.app.state::<FileLocks>(), &self.job, index, result);
                }
                Some(index) => self.job.claims.release(index),
                None => {}
            }
        }
        let update = ItemUpdate {
            job_id: &job_id,
            item,
        };
        let _ = self.app.emit("batch://item", update);
    }

    fn progress(&self, summary: &BatchProgressSummary) {
        let _ = self.app.emit("batch://progress", summary);
    }

    fn done(&self, job: &BatchJobStatus) {
        self.save();
        if !job.replaces_originals {
            self.job.claims.release_all();
        }
        for dir in batch_report_dirs(&self.app) {
            if let Err(error) = crate::batch::report::write_batch_report(&dir, job) {
                eprintln!("[QMO][batch] {error}");
            }
        }
        let _ = self.app.emit("batch://done", job);
    }
}

/// A cut can end under another name than its original.
fn keep_result(locks: &FileLocks, job: &Job, item: usize, result: Option<&str>) {
    let claim = result.map(|path| locks.claim(&[], &[path]));
    // Otherwise it is one of the files that the item already has.
    if let Some(Ok(claim)) = claim {
        job.claims.add(item, claim);
    }
}

fn batch_report_dirs<R: Runtime>(app: &AppHandle<R>) -> Vec<PathBuf> {
    app_paths::data_dir(app)
        .ok()
        .map(|dir| dir.join("logs"))
        .into_iter()
        .chain(app_paths::debug_log_dir())
        .collect()
}

fn is_video(path: &str) -> bool {
    super::ffmpeg_args::classify_path(Path::new(path)) == Some(BatchMediaType::Video)
}

/// The files that an item needs. Those it only reads can also be read by
/// other jobs.
fn claim(locks: &FileLocks, plan: &ItemPlan) -> Result<FileClaim, FileInUse> {
    match plan {
        ItemPlan::Encode(plan) => {
            let mut written = vec![&plan.final_output];
            written.extend(&plan.overwritten_target);
            if plan.replace_original {
                written.push(&plan.input);
                return locks.claim(&[], &written);
            }
            locks.claim(&[&plan.input], &written)
        }
        ItemPlan::Cut(plan) => {
            let source = [Path::new(&plan.request.source)];
            if plan.replaces_original() {
                return locks.claim(&[], &source);
            }
            // The results take whatever name is free when they are ready.
            locks.claim(&source, &[])
        }
    }
}

/// Claims the files of every item. Those that someone else is using are left
/// out, unless that leaves nothing to do.
fn claim_all(
    locks: &FileLocks,
    planned: &mut [PlannedItem],
) -> Result<HashMap<usize, FileClaim>, String> {
    let mut claims = HashMap::new();
    let mut refused = false;
    for (index, item) in planned.iter_mut().enumerate() {
        let Some(plan) = &item.plan else {
            continue;
        };
        match claim(locks, plan) {
            Ok(claim) => {
                claims.insert(index, claim);
            }
            Err(_) => {
                refused = true;
                item.plan = None;
                item.status.state = BatchItemState::Skipped;
                item.status.error = Some(FILE_IN_USE.into());
                item.status.output_path = None;
            }
        }
    }
    if refused && claims.is_empty() {
        return Err(FILE_IN_USE.into());
    }
    Ok(claims)
}

/// Adds a conversion to the queue. Encodes run on their own threads: the
/// app-state mutex is never held while ffmpeg works.
pub fn start_job<R: Runtime>(
    app: &AppHandle<R>,
    mut paths: Vec<String>,
    settings: BatchSettings,
) -> Result<BatchJobStatus, String> {
    let mut seen = HashSet::new();
    paths.retain(|path| seen.insert(path.clone()));
    if paths.is_empty() {
        return Err("Select at least one photo or video.".into());
    }

    // Destructive runs must carry the confirmation the dialog sets. This is
    // checked before a single file is touched.
    if let OutputMode::ReplaceOriginal { confirmed, .. } = &settings.output {
        if !confirmed {
            return Err(
                "Replacing originals was not confirmed — open the confirmation dialog first."
                    .into(),
            );
        }
    }

    (app.state::<EncoderSource>().0)()?;
    let capabilities = app.state::<CapabilityStore>().get()?;
    if contains_heic(&paths) && !capabilities.heic_decode {
        return Err(
                "This FFmpeg build cannot read HEIC/HEIF. Install a full FFmpeg build before converting those files."
                    .into(),
            );
    }
    if requests_unavailable_avif_metadata(&paths, &settings) {
        return Err(
                    "AVIF metadata preservation is unavailable. Disable metadata preservation or choose another image format."
                        .into(),
                );
    }
    if paths.iter().any(|path| is_video(path)) {
        resolve_video_encoding(&settings.video, &capabilities.video_backends)?;
    }

    // Choosing free names and claiming them is one step.
    let gate = app.state::<JobGate>();
    let _turn = gate.enter();
    let locks = app.state::<FileLocks>();
    let mut planned =
        plan_items_with_capabilities(&paths, &settings, &capabilities.video_backends, &|path| {
            locks.is_in_use(path)
        });
    let claims = claim_all(&locks, &mut planned)?;
    let output_dir = planned.iter().find_map(|item| match &item.plan {
        Some(ItemPlan::Encode(plan)) => folder_of(&plan.final_output),
        _ => None,
    });
    let (workspace_id, workspace_root) = open_workspace(app)?;
    let status = BatchJobStatus {
        workspace_id,
        workspace_root,
        ..new_job_status(
            app.state::<JobQueue>().next_job_id(),
            statuses(&planned),
            output_dir,
            matches!(settings.output, OutputMode::ReplaceOriginal { .. }),
        )
    };
    if let Ok(mut guard) = app.state::<SharedState>().lock() {
        let _ = guard.remember_batch_settings(&settings);
    }
    add_job(app, status, settings, planned, claims)
}

/// Adds a cut to the queue. A [`Separate`](crate::cut::CutOutput::Separate)
/// one has an item per piece.
pub fn start_cut<R: Runtime>(
    app: &AppHandle<R>,
    request: &CutRequest,
) -> Result<BatchJobStatus, String> {
    if !is_video(&request.source) {
        return Err("action.notAVideo".into());
    }
    (app.state::<EncoderSource>().0)()?;

    let gate = app.state::<JobGate>();
    let _turn = gate.enter();
    let (workspace_id, workspace_root) = open_workspace(app)?;
    let album = workspace_root.as_deref().map(Path::new);
    let job_id = app.state::<JobQueue>().next_job_id();
    let mut planned = cutting::plan(request, album, &job_id).map_err(|error| {
        error
            .message_key()
            .map_or(error.to_string(), str::to_string)
    })?;
    let claims = claim_all(&app.state::<FileLocks>(), &mut planned)?;
    let output_dir = match &request.destination {
        CutDestination::Folder { path } => Some(path.clone()),
        _ => folder_of(Path::new(&request.source)),
    };
    let replaces = matches!(request.destination, CutDestination::ReplaceOriginal { .. });
    let status = BatchJobStatus {
        kind: JobKind::Cut,
        workspace_id,
        workspace_root,
        ..new_job_status(job_id, statuses(&planned), output_dir, replaces)
    };
    add_job(app, status, one_at_a_time(), planned, claims)
}

/// Where a job that starts now is recorded when it ends, whatever is open by
/// then.
fn open_workspace<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<(Option<WorkspaceId>, Option<String>), String> {
    let state = app.state::<SharedState>();
    let state = state.lock().map_err(|error| error.to_string())?;
    let root = state.folder_path.as_ref();
    let root = root.map(|path| path.to_string_lossy().into_owned());
    Ok((state.workspace_id.clone(), root))
}

/// A cut already uses the whole disk, or the whole encoder.
fn one_at_a_time() -> BatchSettings {
    BatchSettings {
        concurrency: 1,
        ..BatchSettings::default()
    }
}

fn statuses(planned: &[PlannedItem]) -> Vec<BatchItemStatus> {
    planned.iter().map(|item| item.status.clone()).collect()
}

fn folder_of(file: &Path) -> Option<String> {
    file.parent()
        .map(|folder| folder.to_string_lossy().into_owned())
}

/// Later jobs have a higher number, also after a restart.
#[derive(Default)]
pub struct Sequence(AtomicU64);

fn add_job<R: Runtime>(
    app: &AppHandle<R>,
    mut status: BatchJobStatus,
    settings: BatchSettings,
    planned: Vec<PlannedItem>,
    claims: HashMap<usize, FileClaim>,
) -> Result<BatchJobStatus, String> {
    status.queued = true;
    let checkpoint = BatchCheckpoint {
        sequence: app.state::<Sequence>().0.fetch_add(1, Ordering::Relaxed) + 1,
        ..BatchCheckpoint::new(status.clone(), settings, &planned)
    };
    app.state::<CheckpointStore>().save(&checkpoint)?;
    let job = Job::new(status.clone(), ItemClaims::new(claims));
    enqueue(app, job, checkpoint, planned);
    Ok(status)
}

fn enqueue<R: Runtime>(
    app: &AppHandle<R>,
    job: Job,
    checkpoint: BatchCheckpoint,
    planned: Vec<PlannedItem>,
) {
    let settings = checkpoint.settings.clone();
    let events = Arc::new(WindowEvents {
        app: app.clone(),
        job: job.clone(),
        checkpoint: Mutex::new(checkpoint),
    });
    events.progress(&job.status().summary());
    let queue = app.state::<JobQueue>();
    queue.add(job.clone(), move || {
        let encoder = match (events.app.state::<EncoderSource>().0)() {
            Ok(encoder) => encoder,
            Err(error) => return fail_job(&job.status, &error, events.as_ref()),
        };
        let run = || {
            run_job(
                Arc::clone(&job.status),
                planned,
                settings,
                encoder,
                Arc::clone(&events),
                Arc::clone(&job.cancel),
            );
        };
        if catch_unwind(AssertUnwindSafe(run)).is_err() {
            fail_job(
                &job.status,
                "The job stopped unexpectedly.",
                events.as_ref(),
            );
        }
    });
}

#[derive(Serialize)]
pub struct FinalizedJob {
    pub state: FrontendState,
    /// Something the user has to know, like where the originals were kept.
    pub notice: Option<Notice>,
}

/// Closes a finished job: registers the undo entry for replaced originals in
/// the workspace it was started in, and brings the new files into the queue.
/// If that cannot be saved the job stays pending, with its checkpoint, its
/// notes and its files. Safe to call twice.
pub fn finalize_job<R: Runtime>(app: &AppHandle<R>, job_id: &str) -> Result<FinalizedJob, String> {
    let gate = app.state::<JobGate>();
    let _turn = gate.enter();
    let job = app
        .state::<JobQueue>()
        .job(job_id)
        .ok_or_else(|| unknown(job_id))?;
    let status = job.snapshot();
    if status.running {
        return Err("The batch job is still running.".into());
    }

    let state = app.state::<SharedState>();
    let mut guard = state.lock().map_err(|e| e.to_string())?;
    let mut undoable = true;
    if !status.finalized {
        undoable = guard.record_batch(&status)?;
        job.status().finalized = true;
        // From here on it can be undone, which is what the rest was for.
        if let Err(error) = app.state::<CheckpointStore>().close(job_id) {
            eprintln!("[QMO][batch] {error}");
        }
        let notes = status.replacements.iter().filter_map(|done| {
            // Without undo, they are all that tells where the original is.
            done.note.as_ref().filter(|_| undoable)
        });
        for note in notes {
            let _ = std::fs::remove_file(note);
        }
        job.claims.release_all();
    }
    Ok(FinalizedJob {
        state: guard.to_frontend_state(),
        notice: (!undoable).then(|| backups_notice(&status.replacements)),
    })
}

/// Runs `change`, which takes a workspace off the list or moves it, unless one
/// of its jobs is not over: there would be nowhere to record it. No job is
/// added meanwhile.
pub fn without_jobs<R: Runtime, T>(
    app: &AppHandle<R>,
    workspace: &WorkspaceId,
    change: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let gate = app.state::<JobGate>();
    let _turn = gate.enter();
    if app.state::<JobQueue>().is_busy(workspace) {
        return Err(UNFINISHED_JOBS.into());
    }
    change()
}

fn backups_notice(replacements: &[BatchReplacement]) -> Notice {
    let folder = replacements
        .first()
        .and_then(|replaced| Path::new(&replaced.backup_path).parent())
        .unwrap_or_else(|| Path::new(""));
    Notice::new(
        "storage.batchNotUndoable",
        &[("path", folder.display().to_string())],
    )
}

/// Every job that is waiting, running or not recorded yet, and the last ones
/// that are, in the order they were added.
pub fn list_jobs<R: Runtime>(app: &AppHandle<R>) -> Vec<BatchJobStatus> {
    let gate = app.state::<JobGate>();
    let _turn = gate.enter();
    app.state::<JobQueue>().list()
}

/// Restores the interrupted jobs without holding up the first window. The
/// gate stays closed until it is done, so nobody sees an empty queue or
/// touches their files in the meantime.
pub fn resume_in_background<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    std::thread::spawn(move || {
        let gate = app.state::<JobGate>();
        let _open_when_done = OpenOnDrop(&gate);
        resume_interrupted_jobs(&app);
    });
}

/// Puts back the jobs of the last run, in their order. Those that were over
/// only wait for the window to record them. The rest go on with their pending
/// files, and with the output paths saved before shutdown.
fn resume_interrupted_jobs<R: Runtime>(app: &AppHandle<R>) {
    let locks = app.state::<FileLocks>();
    for mut checkpoint in app.state::<CheckpointStore>().load() {
        app.state::<Sequence>()
            .0
            .fetch_max(checkpoint.sequence, Ordering::Relaxed);
        let planned = checkpoint.job.running.then(|| checkpoint.prepare_resume());

        let mut claims = HashMap::new();
        for (index, plan) in checkpoint.plans.iter().enumerate() {
            let state = checkpoint.job.items.get(index).map(|item| item.state);
            let is_needed = match state {
                Some(BatchItemState::Pending | BatchItemState::Running) => planned.is_some(),
                Some(BatchItemState::Done) => checkpoint.job.replaces_originals,
                _ => false,
            };
            // They were all claimed at once before, so nobody has them.
            if let Some(Ok(claim)) = plan
                .as_ref()
                .filter(|_| is_needed)
                .map(|p| claim(&locks, p))
            {
                claims.insert(index, claim);
            }
        }

        let job = Job::new(checkpoint.job.clone(), ItemClaims::new(claims));
        if checkpoint.job.replaces_originals {
            for (index, item) in checkpoint.job.items.iter().enumerate() {
                if item.state == BatchItemState::Done {
                    keep_result(&locks, &job, index, item.output_path.as_deref());
                }
            }
        }
        let Some(planned) = planned else {
            app.state::<JobQueue>().add_finished(job);
            continue;
        };
        if let Err(error) = app.state::<CheckpointStore>().save(&checkpoint) {
            eprintln!("[QMO][batch] {error}");
        }
        enqueue(app, job, checkpoint, planned);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    #[test]
    fn detects_heic_inputs_case_insensitively() {
        assert!(contains_heic(&["C:\\Photos\\IMG_1.HEIC".into()]));
        assert!(contains_heic(&["photo.heif".into()]));
        assert!(!contains_heic(&["photo.jpg".into(), "clip.mov".into()]));
    }

    #[test]
    fn rejects_avif_metadata_only_when_images_are_selected() {
        let mut settings = BatchSettings::default();
        settings.image.format = ImageFormat::Avif;
        settings.image.keep_metadata = true;

        assert!(requests_unavailable_avif_metadata(
            &["photo.jpg".into()],
            &settings
        ));
        assert!(!requests_unavailable_avif_metadata(
            &["clip.mov".into()],
            &settings
        ));
        settings.image.keep_metadata = false;
        assert!(!requests_unavailable_avif_metadata(
            &["photo.jpg".into()],
            &settings
        ));
    }

    #[test]
    fn nobody_gets_in_before_the_interrupted_job_is_restored() {
        let gate = Arc::new(JobGate::default());
        let (sender, receiver) = channel();
        let waiting = Arc::clone(&gate);
        std::thread::spawn(move || {
            drop(waiting.enter());
            let _ = sender.send(());
        });

        assert!(receiver.recv_timeout(Duration::from_millis(100)).is_err());
        drop(OpenOnDrop(&gate));
        assert!(receiver.recv_timeout(Duration::from_secs(10)).is_ok());
    }
}

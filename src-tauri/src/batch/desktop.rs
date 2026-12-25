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
//!
//! A job whose disk is not there keeps its place on the list and its
//! checkpoint, and the others go on without it: see
//! [`BatchJobStatus::waiting_for`].

use super::checkpoint::{BatchCheckpoint, CheckpointStore, SAVE_FAILED};
use super::cutting;
use super::queue::{unknown, Job, JobQueue};
use super::runner::{
    self, cancel_rest, fail_job, new_job_status, plan_items_with_capabilities, run_job,
    BatchEvents, FfmpegEncoder, ItemPlan, MediaEncoder, PlannedItem,
};
use super::video_backend::resolve_video_encoding;
use super::{
    BatchItemState, BatchItemStatus, BatchJobStatus, BatchMediaType, BatchProgressSummary,
    BatchReplacement, BatchSettings, ImageFormat, ItemUpdate, JobKind, OutputMode,
};
use crate::app_paths;
use crate::capabilities::CapabilityStore;
use crate::cut::{CutDestination, CutRequest, Publication};
use crate::file_locks::{FileClaim, FileInUse, FileLocks, ItemClaims};
use crate::models::FrontendState;
use crate::state::SharedState;
use crate::storage::{Notice, Storage, WorkspaceId, UNFINISHED_JOBS, UNREADABLE};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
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
/// Shown when a job is asked to go on and its disk is still not there.
const FOLDER_AWAY: &str = "jobs.folderAway";

/// For the disks of the interrupted jobs to answer. Nobody can add another
/// one until then.
const STARTUP_PATIENCE: Duration = Duration::from_secs(2);
/// For those of a job that the user asks about: they may have to spin up.
const PATIENCE: Duration = Duration::from_secs(10);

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
    changes: AtomicU64,
    saved: Mutex<Saved>,
}

impl<R: Runtime> WindowEvents<R> {
    fn checkpoint(&self) -> MutexGuard<'_, BatchCheckpoint> {
        self.checkpoint
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// On disk when it returns. Whoever arrives while another one is writing
    /// shares the next write: with thousands of files, each takes a while.
    fn save(&self, change: impl FnOnce(&mut BTreeMap<usize, Publication>)) -> Result<(), String> {
        let mine = {
            let mut checkpoint = self.checkpoint();
            change(&mut checkpoint.publishing);
            self.changes.fetch_add(1, Ordering::SeqCst) + 1
        };
        let mut last = self.saved.lock().unwrap_or_else(PoisonError::into_inner);
        if last.changes >= mine {
            return last.result.clone();
        }
        let (checkpoint, changes) = {
            let mut checkpoint = self.checkpoint();
            checkpoint.job = self.job.snapshot();
            (checkpoint.clone(), self.changes.load(Ordering::SeqCst))
        };
        let result = self.app.state::<CheckpointStore>().save(&checkpoint);
        if result.is_err() && last.result.is_ok() {
            warn(&self.app, SAVE_FAILED);
        }
        *last = Saved { changes, result };
        last.result.clone()
    }
}

/// The last time that a job was written, and the changes it took in.
struct Saved {
    changes: u64,
    result: Result<(), String>,
}

fn warn<R: Runtime>(app: &AppHandle<R>, key: &str) {
    app.state::<Arc<Storage>>().notices.add(key, &[]);
}

impl<R: Runtime> BatchEvents for WindowEvents<R> {
    fn item(&self, item: &BatchItemStatus) {
        let (job_id, index, replaces_originals) = {
            let job = self.job.status();
            let index = job.items.iter().position(|other| other.id == item.id);
            (job.job_id.clone(), index, job.replaces_originals)
        };
        if item.state.is_over() {
            // Whoever has to know is told in there.
            let _ = self.save(|results| {
                index.map(|index| results.remove(&index));
            });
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

    fn record(&self, index: usize, result: Option<Publication>) -> Result<(), String> {
        self.save(|results| {
            results.remove(&index);
            results.extend(result.map(|result| (index, result)));
        })
    }

    fn missing_folder(&self, index: usize) -> Option<PathBuf> {
        let folders = self.checkpoint().folders_of(index);
        folders.missing()
    }

    fn waiting(&self, _job: &BatchJobStatus) {
        let _ = self.save(|_| {});
    }

    fn done(&self, job: &BatchJobStatus) {
        let _ = self.save(|_| {});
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
    claim_with(plan, |read, written| locks.claim(read, written))
}

fn claim_with(
    plan: &ItemPlan,
    claim: impl Fn(&[&Path], &[&Path]) -> Result<FileClaim, FileInUse>,
) -> Result<FileClaim, FileInUse> {
    match plan {
        ItemPlan::Encode(plan) => {
            let mut written = vec![plan.final_output.as_path()];
            written.extend(plan.overwritten_target.as_deref());
            if plan.replace_original {
                written.push(&plan.input);
                return claim(&[], &written);
            }
            claim(&[&plan.input], &written)
        }
        ItemPlan::Cut(plan) => {
            let source = [Path::new(&plan.request.source)];
            if plan.replaces_original() {
                return claim(&[], &source);
            }
            // The results take whatever name is free when they are ready.
            claim(&source, &[])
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

/// Files that were being moved together and stopped halfway go back before
/// anything else changes them.
fn settle_blocks<R: Runtime>(app: &AppHandle<R>, files: &[String]) -> Result<(), String> {
    let state = app.state::<SharedState>();
    let mut state = state.lock().map_err(|error| error.to_string())?;
    state.settle_before_using(files)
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

    settle_blocks(app, &paths)?;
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
        settings: Some(settings.clone()),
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

    settle_blocks(app, std::slice::from_ref(&request.source))?;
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

/// Where a job that replaces `paths` would keep their originals, each folder
/// once, so that the user can be told before starting it.
pub fn backup_folders<R: Runtime>(
    app: &AppHandle<R>,
    kind: JobKind,
    paths: &[String],
) -> Result<Vec<String>, String> {
    let (_, album) = open_workspace(app)?;
    let album = album.as_deref().map(Path::new);
    let mut known = HashSet::new();
    Ok(paths
        .iter()
        .map(|path| match kind {
            JobKind::Cut => cutting::backup_dir(Path::new(path), album),
            JobKind::Convert => runner::backup_dir(Path::new(path)),
        })
        .filter(|folder| known.insert(folder.clone()))
        .map(|folder| folder.to_string_lossy().into_owned())
        .collect())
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
    let mut checkpoint = BatchCheckpoint::new(status.clone(), settings, &planned);
    checkpoint.sequence = app.state::<Sequence>().0.fetch_add(1, Ordering::Relaxed) + 1;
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
        changes: AtomicU64::new(0),
        saved: Mutex::new(Saved {
            changes: 0,
            result: Ok(()),
        }),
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
        // Its disk went away while it was being cancelled.
        if job.is_waiting() && job.cancel.load(Ordering::Relaxed) {
            let _ = discard(&events.app, &job.status().job_id.clone());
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
/// notes and its files. The same if it was discarded without its disk and only
/// that disk can tell what it had done. Safe to call twice.
pub fn finalize_job<R: Runtime>(app: &AppHandle<R>, job_id: &str) -> Result<FinalizedJob, String> {
    let discarded = app
        .state::<JobQueue>()
        .job(job_id)
        .filter(|job| job.is_waiting() && !job.status().running);
    if discarded.is_some() {
        // Out of the gate, because it can take long.
        let checkpoint = saved(app, job_id)?;
        if checkpoint.may_be_halfway() {
            wait_for_folders(&checkpoint)?;
        }
    }
    let gate = app.state::<JobGate>();
    let _turn = gate.enter();
    let job = app
        .state::<JobQueue>()
        .job(job_id)
        .ok_or_else(|| unknown(job_id))?;
    if job.status().running {
        return Err("The batch job is still running.".into());
    }
    let was_waiting = job.is_waiting();
    if was_waiting {
        settle(app, &job)?;
    }
    let status = job.snapshot();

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
        if was_waiting {
            // The window did not know what it had done.
            let _ = app.emit("batch://done", job.snapshot());
        }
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
    let found = app
        .state::<CheckpointStore>()
        .load(&app.state::<Arc<Storage>>().notices);
    // All at once: one that does not answer must not add to the others.
    let answers: Vec<_> = found
        .iter()
        .map(|checkpoint| {
            let is_running = checkpoint.job.running;
            let folders = checkpoint.folders(|state| state.is_over() != is_running);
            (folders.ask(), folders)
        })
        .collect();
    let deadline = Instant::now() + STARTUP_PATIENCE;
    for (mut checkpoint, (answer, folders)) in found.into_iter().zip(answers) {
        app.state::<Sequence>()
            .0
            .fetch_max(checkpoint.sequence, Ordering::Relaxed);
        let left = deadline.saturating_duration_since(Instant::now());
        let answered = answer.recv_timeout(left);
        let missing = match &answered {
            Ok(missing) => missing.clone(),
            Err(_) => Some(folders.first()),
        };
        let is_discarded = checkpoint.job.cancelled;
        if !checkpoint.job.running {
            let claims = claims_of(&checkpoint, |plan| match &missing {
                None => claim(&locks, plan),
                Some(_) => claim_by_name(&locks, plan),
            });
            let job = Job::new(checkpoint.job.clone(), ItemClaims::new(claims));
            if missing.is_none() {
                keep_results(&locks, &checkpoint.job, &job);
            }
            app.state::<JobQueue>().add_finished(job);
        } else if let Some(folder) = missing.or_else(|| is_discarded.then(|| folders.first())) {
            hold(app, &checkpoint, &folder);
            let will_answer = matches!(answered, Err(RecvTimeoutError::Timeout));
            if will_answer && !is_discarded {
                let (app, job_id) = (app.clone(), checkpoint.job.job_id.clone());
                std::thread::spawn(move || {
                    if let Ok(None) = answer.recv() {
                        let _ = retry_job(&app, &job_id);
                    }
                });
            }
        } else {
            // They were all claimed at once before, so nobody has them.
            let planned = checkpoint.prepare_resume();
            let claims = claims_of(&checkpoint, |plan| claim(&locks, plan));
            resume(app, checkpoint, planned, claims);
        }
    }
}

/// `planned` comes from its [`BatchCheckpoint::prepare_resume`].
fn resume<R: Runtime>(
    app: &AppHandle<R>,
    checkpoint: BatchCheckpoint,
    planned: Vec<PlannedItem>,
    claims: HashMap<usize, FileClaim>,
) {
    let job = Job::new(checkpoint.job.clone(), ItemClaims::new(claims));
    keep_results(&app.state::<FileLocks>(), &checkpoint.job, &job);
    if app.state::<CheckpointStore>().save(&checkpoint).is_err() {
        warn(app, SAVE_FAILED);
    }
    enqueue(app, job, checkpoint, planned);
}

/// The files that the job still needs. Those that someone has are left out.
fn claims_of(
    checkpoint: &BatchCheckpoint,
    claim: impl Fn(&ItemPlan) -> Result<FileClaim, FileInUse>,
) -> HashMap<usize, FileClaim> {
    needed_plans(checkpoint)
        .filter_map(|(index, plan)| Some((index, claim(plan).ok()?)))
        .collect()
}

fn needed_plans(checkpoint: &BatchCheckpoint) -> impl Iterator<Item = (usize, &ItemPlan)> {
    let job = &checkpoint.job;
    let items = job.items.iter().zip(&checkpoint.plans).enumerate();
    items.filter_map(|(index, (item, plan))| {
        let is_needed = match item.state {
            BatchItemState::Pending | BatchItemState::Running => job.running,
            BatchItemState::Done => job.replaces_originals,
            _ => false,
        };
        plan.as_ref()
            .filter(|_| is_needed)
            .map(|plan| (index, plan))
    })
}

fn claim_by_name(locks: &FileLocks, plan: &ItemPlan) -> Result<FileClaim, FileInUse> {
    claim_with(plan, |read, written| locks.claim_by_name(read, written))
}

fn keep_results(locks: &FileLocks, status: &BatchJobStatus, job: &Job) {
    if !status.replaces_originals {
        return;
    }
    let items = status.items.iter().enumerate();
    for (index, item) in items.filter(|(_, item)| item.state == BatchItemState::Done) {
        keep_result(locks, job, index, item.output_path.as_deref());
    }
}

/// Shows a job whose disk is not there, without touching its checkpoint.
fn hold<R: Runtime>(app: &AppHandle<R>, checkpoint: &BatchCheckpoint, folder: &Path) {
    let mut status = checkpoint.job.clone();
    status.queued = true;
    status.waiting_for = Some(folder.to_string_lossy().into_owned());
    if status.cancelled {
        cancel_rest(&mut status);
    }
    let locks = app.state::<FileLocks>();
    let claims = claims_of(checkpoint, |plan| claim_by_name(&locks, plan));
    let summary = status.summary();
    app.state::<JobQueue>()
        .add_finished(Job::new(status, ItemClaims::new(claims)));
    let _ = app.emit("batch://progress", summary);
}

fn saved<R: Runtime>(app: &AppHandle<R>, job_id: &str) -> Result<BatchCheckpoint, String> {
    let checkpoint = app.state::<CheckpointStore>().read(job_id);
    checkpoint.ok_or_else(|| UNREADABLE.to_string())
}

fn wait_for_folders(checkpoint: &BatchCheckpoint) -> Result<(), String> {
    let folders = checkpoint.folders(|state| !state.is_over());
    match folders.ask().recv_timeout(PATIENCE) {
        Ok(None) => Ok(()),
        _ => Err(FOLDER_AWAY.into()),
    }
}

/// Puts a job that waits for its disk back in the queue, at the end, if the
/// disk is there. Does nothing to one that does not wait.
pub fn retry_job<R: Runtime>(app: &AppHandle<R>, job_id: &str) -> Result<BatchJobStatus, String> {
    let queue = app.state::<JobQueue>();
    let waits = |job: &Job| job.is_waiting() && job.status().running;
    let job = queue.job(job_id).ok_or_else(|| unknown(job_id))?;
    if !waits(&job) {
        return Ok(job.snapshot());
    }
    // Out of the gate, because it can take long.
    wait_for_folders(&saved(app, job_id)?)?;

    let gate = app.state::<JobGate>();
    let _turn = gate.enter();
    let job = queue.job(job_id).ok_or_else(|| unknown(job_id))?;
    if !waits(&job) {
        return Ok(job.snapshot());
    }
    let mut checkpoint = saved(app, job_id)?;
    let locks = app.state::<FileLocks>();
    job.claims.release_all();
    let claims = claims_of(&checkpoint, |plan| claim(&locks, plan));
    if claims.len() < needed_plans(&checkpoint).count() {
        drop(claims);
        for (index, claim) in claims_of(&checkpoint, |plan| claim_by_name(&locks, plan)) {
            job.claims.add(index, claim);
        }
        return Err(FILE_IN_USE.into());
    }
    let planned = checkpoint.prepare_resume();
    let status = checkpoint.job.clone();
    queue.forget(job_id);
    resume(app, checkpoint, planned, claims);
    Ok(status)
}

/// Works for any job, also for one that is still waiting. The rest go on.
pub fn cancel_job<R: Runtime>(app: &AppHandle<R>, job_id: &str) -> Result<(), String> {
    let queue = app.state::<JobQueue>();
    let job = queue.job(job_id).ok_or_else(|| unknown(job_id))?;
    if !job.is_waiting() {
        queue.cancel(job_id)?;
    }
    // Its disk may have gone away just now.
    if job.is_waiting() {
        discard(app, job_id)?;
    }
    Ok(())
}

/// Ends a job that waits for its disk. What it had done is recorded by
/// [`finalize_job`], and until then its checkpoint stays.
fn discard<R: Runtime>(app: &AppHandle<R>, job_id: &str) -> Result<(), String> {
    let gate = app.state::<JobGate>();
    let _turn = gate.enter();
    let job = app
        .state::<JobQueue>()
        .job(job_id)
        .ok_or_else(|| unknown(job_id))?;
    if !job.is_waiting() || !job.status().running {
        return Ok(());
    }
    let mut checkpoint = saved(app, job_id)?;
    checkpoint.job.cancelled = true;
    app.state::<CheckpointStore>().save(&checkpoint)?;
    cancel_rest(&mut job.status());
    let status = job.snapshot();
    let _ = app.emit("batch://progress", status.summary());
    let _ = app.emit("batch://done", status);
    Ok(())
}

/// Finds out what a discarded job had done, and puts back what it left
/// halfway. Its folders are there, unless nothing depends on them.
fn settle<R: Runtime>(app: &AppHandle<R>, job: &Job) -> Result<(), String> {
    let mut checkpoint = saved(app, &job.snapshot().job_id)?;
    if checkpoint.may_be_halfway() {
        checkpoint.prepare_resume();
    }
    checkpoint.job.waiting_for = None;
    cancel_rest(&mut checkpoint.job);
    app.state::<CheckpointStore>().save(&checkpoint)?;
    *job.status() = checkpoint.job;
    Ok(())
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

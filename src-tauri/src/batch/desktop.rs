//! Runs batch jobs inside the desktop app: start, resume after a restart and
//! apply the result. The runner knows nothing about windows or checkpoints;
//! this module connects it to both.

use super::checkpoint::{BatchCheckpoint, BatchCheckpointStore};
use super::runner::{
    new_job_status, plan_items_with_capabilities, BatchEvents, FfmpegEncoder, SharedBatchState,
};
use super::video_backend::resolve_video_encoding;
use super::{
    BatchItemStatus, BatchJobStatus, BatchMediaType, BatchProgressSummary, BatchSettings,
    ImageFormat, OutputMode,
};
use crate::app_paths;
use crate::capabilities::CapabilityStore;
use crate::models::FrontendState;
use crate::state::SharedState;
use crate::storage::Notice;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use tauri::{AppHandle, Emitter, Manager, Runtime};

/// Serialises changes to *which* job is active, and keeps everyone out until
/// the job interrupted by the last shutdown has been restored.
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

/// Forwards runner updates to the window. Channel names are prefixed so they
/// cannot collide with other events.
struct WindowEvents<R: Runtime> {
    app: AppHandle<R>,
    report_dirs: Vec<PathBuf>,
    checkpoint: Option<CheckpointWriter>,
}

#[derive(Clone)]
struct CheckpointWriter {
    store: BatchCheckpointStore,
    checkpoint: Arc<Mutex<BatchCheckpoint>>,
}

impl CheckpointWriter {
    fn save_job(&self, job: BatchJobStatus) {
        let Ok(mut checkpoint) = self.checkpoint.lock() else {
            return;
        };
        checkpoint.update_job(job);
        if let Err(error) = self.store.save(&checkpoint) {
            eprintln!("[QMO][batch] {error}");
        }
    }
}

impl<R: Runtime> BatchEvents for WindowEvents<R> {
    fn item(&self, item: &BatchItemStatus) {
        let _ = self.app.emit("batch://item", item);
        if matches!(
            item.state,
            crate::batch::BatchItemState::Done
                | crate::batch::BatchItemState::Skipped
                | crate::batch::BatchItemState::Failed
                | crate::batch::BatchItemState::Cancelled
        ) {
            let job_id = self
                .checkpoint
                .as_ref()
                .and_then(|writer| writer.checkpoint.lock().ok().map(|c| c.job.job_id.clone()));
            if let Some(job_id) = job_id {
                let snapshot = self
                    .app
                    .state::<SharedBatchState>()
                    .lock()
                    .ok()
                    .and_then(|runner| runner.snapshot(&job_id));
                if let (Some(writer), Some(snapshot)) = (&self.checkpoint, snapshot) {
                    writer.save_job(snapshot);
                }
            }
        }
    }

    fn progress(&self, summary: &BatchProgressSummary) {
        let _ = self.app.emit("batch://progress", summary);
    }

    fn done(&self, job: &BatchJobStatus) {
        if let Some(writer) = &self.checkpoint {
            writer.save_job(job.clone());
        }
        for dir in &self.report_dirs {
            if let Err(error) = crate::batch::report::write_batch_report(dir, job) {
                eprintln!("[QMO][batch] {error}");
            }
        }
        let _ = self.app.emit("batch://done", job);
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

fn window_events<R: Runtime>(
    app: &AppHandle<R>,
    checkpoint: Option<CheckpointWriter>,
) -> Arc<WindowEvents<R>> {
    Arc::new(WindowEvents {
        app: app.clone(),
        report_dirs: batch_report_dirs(app),
        checkpoint,
    })
}

/// Starts a batch job. Encodes run on their own threads: the app-state mutex
/// is never held while ffmpeg works.
pub fn start_job<R: Runtime>(
    app: &AppHandle<R>,
    paths: Vec<String>,
    settings: BatchSettings,
) -> Result<BatchJobStatus, String> {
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

    let encoder = Arc::new(FfmpegEncoder::locate()?);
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
    let contains_video = paths.iter().any(|path| {
        crate::batch::ffmpeg_args::classify_path(Path::new(path)) == Some(BatchMediaType::Video)
    });
    if contains_video {
        resolve_video_encoding(&settings.video, &capabilities.video_backends)?;
    }

    // Checking that nothing runs and registering the new job is one step.
    let gate = app.state::<JobGate>();
    let _turn = gate.enter();
    let batch = app.state::<SharedBatchState>();
    {
        let runner = batch.lock().map_err(|e| e.to_string())?;
        if let Some(active) = runner.active_job_id() {
            if let Some(job) = runner.snapshot(&active) {
                if job.running {
                    return Err("A batch job is already running.".into());
                }
                if !job.finalized {
                    return Err(
                        "Finish the previous batch result before starting another job.".into(),
                    );
                }
            }
        }
    }

    let plans = plan_items_with_capabilities(&paths, &settings, &capabilities.video_backends);
    let statuses: Vec<BatchItemStatus> =
        plans.iter().map(|planned| planned.status.clone()).collect();
    let output_dir = plans
        .iter()
        .find_map(|planned| planned.plan.as_ref())
        .and_then(|plan| plan.final_output.parent())
        .map(|dir| dir.to_string_lossy().to_string());
    let replaces_originals = matches!(settings.output, OutputMode::ReplaceOriginal { .. });

    let job_id = {
        let mut runner = batch.lock().map_err(|e| e.to_string())?;
        runner.next_job_id()
    };
    let mut status = new_job_status(job_id.clone(), statuses, output_dir, replaces_originals);
    status.workspace_id = app
        .state::<SharedState>()
        .lock()
        .map_err(|error| error.to_string())?
        .workspace_id
        .clone();
    let job = Arc::new(Mutex::new(status));
    let cancel = Arc::new(AtomicBool::new(false));

    if let Ok(mut guard) = app.state::<SharedState>().lock() {
        let _ = guard.remember_batch_settings(&settings);
    }

    let snapshot = job.lock().map_err(|e| e.to_string())?.clone();
    let app_data_dir = app_paths::data_dir(app)?;
    let store = BatchCheckpointStore::new(&app_data_dir);
    let checkpoint = Arc::new(Mutex::new(BatchCheckpoint::new(
        snapshot.clone(),
        settings.clone(),
        &plans,
    )));
    {
        let guard = checkpoint.lock().map_err(|error| error.to_string())?;
        store.save(&guard)?;
    }
    {
        let mut runner = batch.lock().map_err(|e| e.to_string())?;
        runner.register(Arc::clone(&job), Arc::clone(&cancel), &job_id);
    }
    let events = window_events(app, Some(CheckpointWriter { store, checkpoint }));
    let thread_job = Arc::clone(&job);
    std::thread::spawn(move || {
        crate::batch::runner::run_job(thread_job, plans, settings, encoder, events, cancel);
    });

    Ok(snapshot)
}

#[derive(Serialize)]
pub struct FinalizedJob {
    pub state: FrontendState,
    /// Something the user has to know, like where the originals were kept.
    pub notice: Option<Notice>,
}

/// Closes a finished job: registers the undo entry for replaced originals in
/// the workspace it was started in, and rebuilds the queue. If that cannot be
/// saved the job stays pending, with its checkpoint. Safe to call twice.
pub fn finalize_job<R: Runtime>(app: &AppHandle<R>, job_id: &str) -> Result<FinalizedJob, String> {
    let gate = app.state::<JobGate>();
    let _turn = gate.enter();
    let batch = app.state::<SharedBatchState>();
    let (job_handle, workspace, replacements) = {
        let runner = batch.lock().map_err(|e| e.to_string())?;
        let handle = runner
            .job(job_id)
            .ok_or_else(|| format!("Unknown batch job: {job_id}"))?;
        let guard = handle.lock().map_err(|e| e.to_string())?;
        if guard.running {
            return Err("The batch job is still running.".into());
        }
        let replacements = if guard.finalized {
            Vec::new()
        } else {
            guard
                .replacements
                .iter()
                .map(|r| {
                    (
                        r.backup_path.clone(),
                        r.original_path.clone(),
                        r.converted_path.clone(),
                    )
                })
                .collect()
        };
        let workspace = guard.workspace_id.clone();
        drop(guard);
        (handle, workspace, replacements)
    };

    let state = app.state::<SharedState>();
    let mut guard = state.lock().map_err(|e| e.to_string())?;
    let undoable = guard.record_batch(workspace.as_ref(), &replacements)?;
    let frontend = guard.to_frontend_state();
    let store = BatchCheckpointStore::new(guard.storage.data_dir());
    drop(guard);
    if let Some(mut checkpoint) = store.load()? {
        checkpoint.job.finalized = true;
        store.save(&checkpoint)?;
    }

    job_handle
        .lock()
        .map_err(|error| error.to_string())?
        .finalized = true;
    batch
        .lock()
        .map_err(|error| error.to_string())?
        .clear_active(job_id);
    store.clear()?;
    Ok(FinalizedJob {
        state: frontend,
        notice: (!undoable).then(|| backups_notice(&replacements)),
    })
}

fn backups_notice(replacements: &[(String, String, String)]) -> Notice {
    let folder = replacements
        .first()
        .and_then(|(backup, _, _)| Path::new(backup).parent())
        .unwrap_or_else(|| Path::new(""));
    Notice::new(
        "storage.batchNotUndoable",
        &[("path", folder.display().to_string())],
    )
}

/// The job currently registered, if any.
pub fn active_job<R: Runtime>(app: &AppHandle<R>) -> Result<Option<BatchJobStatus>, String> {
    let gate = app.state::<JobGate>();
    let _turn = gate.enter();
    let batch = app.state::<SharedBatchState>();
    let runner = batch.lock().map_err(|error| error.to_string())?;
    Ok(runner
        .active_job_id()
        .and_then(|job_id| runner.snapshot(&job_id)))
}

/// Restores the active checkpoint without holding up the first window. The
/// gate stays closed until it is done, so nobody sees "no active job" or
/// starts a second one in the meantime.
pub fn resume_in_background<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    std::thread::spawn(move || {
        let gate = app.state::<JobGate>();
        let _open_when_done = OpenOnDrop(&gate);
        if let Err(error) = resume_interrupted_batch_job(&app) {
            eprintln!("[QMO][batch] Could not restore batch checkpoint: {error}");
        }
    });
}

/// Restores the active checkpoint. A completed job is
/// registered so the UI can finalize it. A process-interrupted job restarts
/// only its pending files with the output paths saved before shutdown.
fn resume_interrupted_batch_job<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let app_data_dir = app_paths::data_dir(app)?;
    let store = BatchCheckpointStore::new(&app_data_dir);
    let Some(mut checkpoint) = store.load()? else {
        return Ok(());
    };
    if checkpoint.job.finalized {
        return store.clear();
    }

    let was_running = checkpoint.job.running;
    let plans = was_running.then(|| checkpoint.prepare_resume());
    let job_id = checkpoint.job.job_id.clone();
    let settings = checkpoint.settings.clone();
    let job = Arc::new(Mutex::new(checkpoint.job.clone()));
    let cancel = Arc::new(AtomicBool::new(false));

    if !was_running {
        let batch = app.state::<SharedBatchState>();
        batch
            .lock()
            .map_err(|error| error.to_string())?
            .register(job, cancel, &job_id);
        return Ok(());
    }

    let checkpoint = Arc::new(Mutex::new(checkpoint));
    {
        let guard = checkpoint.lock().map_err(|error| error.to_string())?;
        store.save(&guard)?;
    }
    {
        let batch = app.state::<SharedBatchState>();
        batch.lock().map_err(|error| error.to_string())?.register(
            Arc::clone(&job),
            Arc::clone(&cancel),
            &job_id,
        );
    }
    let writer = CheckpointWriter { store, checkpoint };
    let events = window_events(app, Some(writer.clone()));
    let Some(plans) = plans else {
        return Ok(());
    };
    let encoder = match FfmpegEncoder::locate() {
        Ok(encoder) => Arc::new(encoder),
        Err(error) => {
            let snapshot = {
                let mut guard = job.lock().map_err(|lock_error| lock_error.to_string())?;
                for item in &mut guard.items {
                    if item.state == crate::batch::BatchItemState::Pending {
                        item.state = crate::batch::BatchItemState::Failed;
                        item.error = Some(format!("Could not resume after restart: {error}"));
                    }
                }
                guard.running = false;
                guard.failed = guard
                    .items
                    .iter()
                    .filter(|item| item.state == crate::batch::BatchItemState::Failed)
                    .count();
                guard.finished_at = Some(chrono::Local::now().to_rfc3339());
                guard.clone()
            };
            writer.save_job(snapshot);
            return Ok(());
        }
    };

    let thread_job = Arc::clone(&job);
    std::thread::spawn(move || {
        crate::batch::runner::run_job(thread_job, plans, settings, encoder, events, cancel);
    });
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

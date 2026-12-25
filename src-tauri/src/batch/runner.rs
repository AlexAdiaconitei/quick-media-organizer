//! Works through the files of one job.
//!
//! Deliberately independent from `AppState`: encoding a folder takes minutes,
//! and holding the app-state mutex for that long would freeze every other
//! command. Workers only touch the job's own mutex, for microseconds at a time.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::cutting::{self, CutPlan};
use super::ffmpeg_args::{
    classify_path, image_flags, output_extension, output_file_name, resolve_output_path,
    temp_output_path,
};
use super::pace::Pace;
#[cfg(test)]
use super::video_backend::software_capability;
use super::video_backend::{
    backend_label, next_attempt_index, resolve_video_encoding, VideoEncodeAttempt,
    VideoEncodingPlan,
};
use super::{
    AudioMode, BatchItemState, BatchItemStatus, BatchJobStatus, BatchMediaType,
    BatchProgressSummary, BatchReplacement, BatchSettings, ConflictPolicy, JobKind, OutputMode,
    VideoBackend, VideoBackendCapability,
};
use crate::backups;
use crate::cut::{
    self, move_to_free_name, names_beside, CutContext, CutError, CutRequest, Fingerprint,
    PreparedCut, Publication,
};
use crate::fs_util::{
    apply_timestamps, copy_file_preserve, read_timestamps, remove_file, rename_new,
    rename_once_free,
};
use crate::path_util::{is_path_inside_root, prefixed_name, REPLACING_PREFIX};
use crate::video::{backup_file_name, EncodeRequest, FfmpegTools, CANCELLED};

const PROGRESS_EVENT_INTERVAL: Duration = Duration::from_millis(250);

/// Encoding backend. Abstracted so the runner can be tested without ffmpeg.
pub trait MediaEncoder: Send + Sync {
    fn probe_duration(&self, path: &Path) -> Option<f64>;

    fn encode(&self, request: EncodeRequest<'_>) -> Result<(), String>;

    fn cut(&self, request: &CutRequest, work: CutWork<'_>) -> Result<PreparedCut, CutError>;
}

/// See the fields of the same name in [`CutContext`].
pub struct CutWork<'a> {
    pub backup_dir: &'a Path,
    pub temp_tag: &'a str,
    pub cancel: &'a AtomicBool,
    pub on_progress: &'a (dyn Fn(f32) + Sync),
}

/// Finds out which video encoders work here. Can take seconds.
pub type FindBackends = dyn Fn() -> Result<Vec<VideoBackendCapability>, String> + Send + Sync;

pub struct FfmpegEncoder {
    tools: FfmpegTools,
    video_backends: Box<FindBackends>,
}

impl FfmpegEncoder {
    pub fn locate() -> Result<Self, String> {
        Ok(Self {
            tools: FfmpegTools::locate()?,
            video_backends: Box::new(|| Ok(Vec::new())),
        })
    }

    /// Exact cuts need to know them.
    pub fn with_backends(
        mut self,
        find: impl Fn() -> Result<Vec<VideoBackendCapability>, String> + Send + Sync + 'static,
    ) -> Self {
        self.video_backends = Box::new(find);
        self
    }

    #[cfg(test)]
    pub fn capabilities(&self) -> crate::batch::FfmpegCapabilities {
        self.tools.detect_capabilities().capabilities
    }
}

impl MediaEncoder for FfmpegEncoder {
    fn probe_duration(&self, path: &Path) -> Option<f64> {
        self.tools.probe_duration(path).ok()
    }

    fn encode(&self, request: EncodeRequest<'_>) -> Result<(), String> {
        self.tools.encode(request)
    }

    fn cut(&self, request: &CutRequest, work: CutWork<'_>) -> Result<PreparedCut, CutError> {
        cut::prepare(
            request,
            &CutContext {
                tools: &self.tools,
                video_backends: &*self.video_backends,
                backup_dir: work.backup_dir,
                temp_tag: work.temp_tag,
                cancel: work.cancel,
                on_progress: work.on_progress,
            },
        )
    }
}

/// Where job updates go. `TauriEvents` emits to the window; tests collect them.
pub trait BatchEvents: Send + Sync {
    fn item(&self, item: &BatchItemStatus);
    fn progress(&self, summary: &BatchProgressSummary);
    fn done(&self, job: &BatchJobStatus);

    /// Writes down that an item is being worked on and, once it has a result
    /// about to get its name, how to recognise it. On disk when it returns:
    /// after a crash, this is what tells whether the item was halfway.
    fn record(&self, _index: usize, _result: Option<Publication>) -> Result<(), String> {
        Ok(())
    }

    /// A folder that the item needs and that is not there.
    fn missing_folder(&self, _index: usize) -> Option<PathBuf> {
        None
    }

    /// The job stopped because of that, with work left.
    fn waiting(&self, _job: &BatchJobStatus) {}
}

/// One unit of work, fully resolved before any worker starts, so two workers
/// can never race for the same output name.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EncodePlan {
    pub input: PathBuf,
    pub temp_output: PathBuf,
    pub final_output: PathBuf,
    /// Ordered attempts. Video plans may move from hardware to software and
    /// from copied audio to AAC according to the classified FFmpeg error.
    pub attempts: Vec<VideoEncodeAttempt>,
    pub resolved_backend: Option<VideoBackend>,
    pub media_type: BatchMediaType,
    pub replace_original: bool,
    pub backup: bool,
    /// A different file already occupying `final_output`, which the user chose
    /// to overwrite. When replacing originals, only after it has its own backup
    /// and rollback path. A file that arrives later is never overwritten.
    pub overwritten_target: Option<PathBuf>,
    /// `input` and `overwritten_target` when this was planned. They tell, after
    /// a crash, whether they were already replaced. 0.2.0 did not write them.
    #[serde(default)]
    pub input_file: Option<Fingerprint>,
    #[serde(default)]
    pub overwritten_file: Option<Fingerprint>,
}

impl EncodePlan {
    /// Whether some file of the user makes way for the result.
    pub fn replaces_files(&self) -> bool {
        self.replace_original || self.overwritten_target.is_some()
    }
}

/// How to do one item. Conversions look in a checkpoint as they did in 0.2.0,
/// which knew nothing else.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ItemPlan {
    Cut(Box<CutPlan>),
    Encode(Box<EncodePlan>),
}

impl ItemPlan {
    pub fn replaces_files(&self) -> bool {
        match self {
            Self::Encode(plan) => plan.replaces_files(),
            Self::Cut(plan) => plan.replaces_original(),
        }
    }

    #[cfg(test)]
    pub fn encode(&self) -> &EncodePlan {
        match self {
            Self::Encode(plan) => plan,
            Self::Cut(_) => panic!("this is a cut"),
        }
    }
}

pub struct PlannedItem {
    pub status: BatchItemStatus,
    pub plan: Option<ItemPlan>,
}

/// Builds the work list. Unsupported or unreadable files come back already
/// marked as failed/skipped instead of blowing up the whole job.
#[cfg(test)]
pub fn plan_items(paths: &[String], settings: &BatchSettings) -> Vec<PlannedItem> {
    plan_items_with_capabilities(paths, settings, &[software_capability()], &|_| false)
}

///
/// `is_in_use` tells which names other jobs are going to write, although there
/// is nothing there yet.
pub fn plan_items_with_capabilities(
    paths: &[String],
    settings: &BatchSettings,
    video_backends: &[VideoBackendCapability],
    is_in_use: &dyn Fn(&Path) -> bool,
) -> Vec<PlannedItem> {
    let mut reserved: Vec<PathBuf> = Vec::new();
    let mut planned: Vec<PlannedItem> = Vec::new();

    for (index, raw) in paths.iter().enumerate() {
        let source = PathBuf::from(raw);
        let media_type = classify_path(&source);
        let size_before = fs::metadata(&source).map(|m| m.len()).unwrap_or(0);

        let mut status = BatchItemStatus::new(
            raw,
            media_type.unwrap_or(BatchMediaType::Image),
            size_before,
        );

        let Some(media_type) = media_type else {
            status.state = BatchItemState::Failed;
            status.error = Some("Unsupported file type.".into());
            planned.push(PlannedItem { status, plan: None });
            continue;
        };

        if !source.is_file() {
            status.state = BatchItemState::Failed;
            status.error = Some("File not found.".into());
            planned.push(PlannedItem { status, plan: None });
            continue;
        }

        match build_plan(
            &source,
            media_type,
            settings,
            index,
            &|path| is_in_use(path) || reserved.iter().any(|taken| taken == path),
            video_backends,
        ) {
            Ok(PlanOutcome::Work(plan)) => {
                reserved.push(plan.final_output.clone());
                status.output_path = Some(plan.final_output.to_string_lossy().to_string());
                planned.push(PlannedItem {
                    status,
                    plan: Some(ItemPlan::Encode(plan)),
                });
            }
            Ok(PlanOutcome::Skip(reason)) => {
                status.state = BatchItemState::Skipped;
                status.error = Some(reason);
                planned.push(PlannedItem { status, plan: None });
            }
            Err(error) => {
                status.state = BatchItemState::Failed;
                status.error = Some(error);
                planned.push(PlannedItem { status, plan: None });
            }
        }
    }

    planned
}

/// Outcome of planning one file: real work, or a reason to leave it alone.
enum PlanOutcome {
    Work(Box<EncodePlan>),
    Skip(String),
}

fn build_plan(
    source: &Path,
    media_type: BatchMediaType,
    settings: &BatchSettings,
    index: usize,
    is_reserved: &dyn Fn(&Path) -> bool,
    video_backends: &[VideoBackendCapability],
) -> Result<PlanOutcome, String> {
    let ext = output_extension(media_type, settings, source)?;
    let (attempts, resolved_backend) = match media_type {
        BatchMediaType::Video => {
            let video = resolve_video_encoding(&settings.video, video_backends)?;
            (video.attempts, Some(video.resolved_backend))
        }
        BatchMediaType::Image => (
            vec![VideoEncodeAttempt {
                backend: VideoBackend::Software,
                audio: AudioMode::Drop,
                input_flags: Vec::new(),
                output_flags: image_flags(&settings.image, &ext)?,
            }],
            None,
        ),
    };

    let source_dir = source
        .parent()
        .ok_or_else(|| "File has no parent folder.".to_string())?
        .to_path_buf();

    let (final_output, replace_original, backup, overwritten_target) = match &settings.output {
        OutputMode::ReplaceOriginal { backup, confirmed } => {
            if !confirmed {
                return Err(
                    "Replacing originals was not confirmed. Re-open the confirmation dialog."
                        .into(),
                );
            }
            let requested = source.with_extension(&ext);
            if requested == source {
                (requested, true, *backup, None)
            } else {
                let reserved_collision = is_reserved(&requested);
                if reserved_collision && settings.on_conflict == ConflictPolicy::Overwrite {
                    return Err(format!(
                        "Two selected files resolve to the same output: {}.",
                        requested.display()
                    ));
                }

                let occupied = requested.exists() || reserved_collision;
                match (occupied, settings.on_conflict) {
                    (false, _) => (requested, true, *backup, None),
                    (true, ConflictPolicy::Skip) => {
                        return Ok(PlanOutcome::Skip("A converted file already exists.".into()));
                    }
                    (true, ConflictPolicy::Rename) => {
                        let exists =
                            |candidate: &Path| candidate.exists() || is_reserved(candidate);
                        let resolved = resolve_output_path(
                            source,
                            &source_dir,
                            &ext,
                            None,
                            ConflictPolicy::Rename,
                            &exists,
                        )?
                        .ok_or_else(|| "Could not resolve a replacement name.".to_string())?;
                        (resolved, true, *backup, None)
                    }
                    (true, ConflictPolicy::Overwrite) => {
                        (requested.clone(), true, *backup, Some(requested))
                    }
                }
            }
        }
        mode => {
            let dest_dir = match mode {
                OutputMode::Subfolder { name } => source_dir.join(sanitize_folder_name(name)),
                OutputMode::CustomFolder { path } => PathBuf::from(path),
                OutputMode::ReplaceOriginal { .. } => unreachable!(),
            };

            // Never re-compress what a previous run already produced.
            if is_path_inside_root(&dest_dir, source) {
                return Ok(PlanOutcome::Skip(
                    "Already in the output folder — skipped so it is not re-compressed.".into(),
                ));
            }

            fs::create_dir_all(&dest_dir)
                .map_err(|e| format!("Cannot create {}: {e}", dest_dir.display()))?;

            let requested = dest_dir.join(output_file_name(
                source,
                &ext,
                settings.name_suffix.as_deref(),
            ));
            if settings.on_conflict == ConflictPolicy::Overwrite && is_reserved(&requested) {
                return Err(format!(
                    "Two selected files resolve to the same output: {}.",
                    requested.display()
                ));
            }

            let exists = |candidate: &Path| candidate.exists() || is_reserved(candidate);
            let Some(resolved) = resolve_output_path(
                source,
                &dest_dir,
                &ext,
                settings.name_suffix.as_deref(),
                settings.on_conflict,
                &exists,
            )?
            else {
                return Ok(PlanOutcome::Skip("A converted file already exists.".into()));
            };
            let overwritten = (settings.on_conflict == ConflictPolicy::Overwrite
                && resolved.exists())
            .then(|| resolved.clone());
            (resolved, false, false, overwritten)
        }
    };

    Ok(PlanOutcome::Work(Box::new(EncodePlan {
        input: source.to_path_buf(),
        temp_output: temp_output_path(&final_output, index),
        final_output,
        attempts,
        resolved_backend,
        media_type,
        replace_original,
        backup,
        input_file: Fingerprint::of(source).ok(),
        overwritten_file: overwritten_target
            .as_deref()
            .and_then(|target| Fingerprint::of(target).ok()),
        overwritten_target,
    })))
}

fn sanitize_folder_name(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .filter(|c| !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .collect();
    if cleaned.is_empty() {
        "_optimized".to_string()
    } else {
        cleaned
    }
}

/// Runs every planned item, `settings.concurrency` at a time.
pub fn run_job<E, V>(
    job: Arc<Mutex<BatchJobStatus>>,
    plans: Vec<PlannedItem>,
    settings: BatchSettings,
    encoder: Arc<E>,
    events: Arc<V>,
    cancel: Arc<AtomicBool>,
) where
    E: MediaEncoder + ?Sized,
    V: BatchEvents,
{
    let work: Vec<(usize, ItemPlan)> = plans
        .iter()
        .enumerate()
        .filter_map(|(index, planned)| planned.plan.clone().map(|plan| (index, plan)))
        .collect();

    // Rebuild aggregates from statuses so a resumed job keeps its completed
    // work while a fresh job counts planning failures exactly once.
    let pace = {
        let mut guard = job.lock().unwrap_or_else(PoisonError::into_inner);
        recalculate_terminal_state(&mut guard);
        guard.queued = false;
        Pace::start(&guard.items, weights(&guard.items, &plans))
    };

    // Items that never got a plan already carry their final state.
    for planned in &plans {
        if planned.plan.is_none() {
            events.item(&planned.status);
        }
    }
    emit_progress(&job, &pace, events.as_ref());

    let next = AtomicUsize::new(0);
    let workers = settings.concurrency.clamp(1, 8).min(work.len().max(1));
    // Many consumer GPU drivers become unstable when several encoders are
    // opened concurrently. CPU and still-image work remain fully concurrent.
    // Jobs take turns, so a gate per job is enough.
    let hardware_gate = Mutex::new(());
    let missing_folder = OnceLock::new();
    let context = ProcessContext {
        settings: &settings,
        job: &job,
        encoder: encoder.as_ref(),
        events: events.as_ref(),
        cancel: &cancel,
        hardware_gate: &hardware_gate,
        missing_folder: &missing_folder,
        pace: &pace,
    };

    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while !cancel.load(Ordering::Relaxed) && missing_folder.get().is_none() {
                    let Some((index, plan)) = work.get(next.fetch_add(1, Ordering::Relaxed)) else {
                        break;
                    };
                    process_one(*index, plan, &context);
                }
            });
        }
    });

    match missing_folder.get() {
        Some(folder) => wait_for_folder(&job, folder, events.as_ref()),
        None => finish_job(&job, &cancel, events.as_ref()),
    }
}

/// How much of the job each item is: seconds for the pieces of a cut, which
/// come from the same file, and bytes for the rest. Pieces that were ready
/// before a restart no longer count.
fn weights(items: &[BatchItemStatus], plans: &[PlannedItem]) -> Vec<f64> {
    let is_cut = plans
        .iter()
        .any(|planned| matches!(planned.plan, Some(ItemPlan::Cut(_))));
    items
        .iter()
        .zip(plans)
        .map(|(item, planned)| match &planned.plan {
            Some(ItemPlan::Cut(plan)) => plan.seconds(),
            None if is_cut => 0.0,
            _ => item.size_before.max(1) as f64,
        })
        .collect()
}

pub(super) struct ProcessContext<'a, E: ?Sized, V> {
    settings: &'a BatchSettings,
    job: &'a Mutex<BatchJobStatus>,
    pub encoder: &'a E,
    events: &'a V,
    pub cancel: &'a AtomicBool,
    hardware_gate: &'a Mutex<()>,
    missing_folder: &'a OnceLock<PathBuf>,
    pub pace: &'a Pace,
}

impl<E: ?Sized, V> ProcessContext<'_, E, V> {
    /// Kept until the job is recorded in its workspace.
    pub fn add_replacements(&self, replacements: impl IntoIterator<Item = BatchReplacement>) {
        let mut job = self.job.lock().unwrap_or_else(PoisonError::into_inner);
        job.replacements.extend(replacements);
    }
}

impl<E: ?Sized, V: BatchEvents> ProcessContext<'_, E, V> {
    /// See [`BatchEvents::record`]. Only fails if a file is at stake: without
    /// that note, a crash halfway could lose the way back to it.
    pub fn record(
        &self,
        index: usize,
        replaces_files: bool,
        result: Option<Publication>,
    ) -> Result<(), String> {
        let recorded = self.events.record(index, result);
        recorded.or_else(|error| if replaces_files { Err(error) } else { Ok(()) })
    }
}

fn process_one<E: MediaEncoder + ?Sized, V: BatchEvents>(
    index: usize,
    plan: &ItemPlan,
    context: &ProcessContext<'_, E, V>,
) {
    let (job, events) = (context.job, context.events);
    if let Some(status) = update_item(job, index, |item| {
        item.state = BatchItemState::Running;
        item.progress = 0.0;
        if let ItemPlan::Encode(plan) = plan {
            item.encoder_backend = plan.resolved_backend;
        }
    }) {
        events.item(&status);
    }

    let last_emit = Mutex::new(Instant::now() - PROGRESS_EVENT_INTERVAL);
    let on_progress = |progress: f32| {
        let Ok(mut last_emit) = last_emit.lock() else {
            return;
        };
        if last_emit.elapsed() < PROGRESS_EVENT_INTERVAL && progress < 1.0 {
            return;
        }
        *last_emit = Instant::now();
        drop(last_emit);
        if let Some(status) = update_item(job, index, |item| {
            item.progress = progress;
        }) {
            events.item(&status);
            emit_progress(job, context.pace, events);
        }
    };

    let recorded = context.record(index, plan.replaces_files(), None);
    let outcome = recorded.and_then(|()| match plan {
        ItemPlan::Encode(plan) => encode(index, plan, context, &on_progress)
            .and_then(|original| finalize_output(index, plan, original, context))
            .inspect_err(|_| {
                let _ = fs::remove_file(&plan.temp_output);
            }),
        // It deletes its own temporary files.
        ItemPlan::Cut(plan) => cutting::run(index, plan, context, &on_progress),
    });
    if outcome.as_ref().is_err_and(|error| error != CANCELLED) {
        // It says nothing about the file. The item stays as it is, because it
        // may be halfway.
        if let Some(folder) = events.missing_folder(index) {
            let _ = context.missing_folder.set(folder);
            return;
        }
    }

    let status = update_item(job, index, |item| match outcome {
        Ok(ItemOutcome::Done {
            output_path,
            size_after,
            notes,
        }) => {
            item.state = BatchItemState::Done;
            item.progress = 1.0;
            item.size_after = Some(size_after);
            item.output_path = Some(output_path);
            item.error = None;
            item.notes = notes;
        }
        Ok(ItemOutcome::Skipped { reason }) => {
            item.state = BatchItemState::Skipped;
            item.progress = 1.0;
            item.error = Some(reason);
        }
        Err(error) if error == CANCELLED => item.state = BatchItemState::Cancelled,
        Err(error) => {
            item.state = BatchItemState::Failed;
            item.error = Some(error);
        }
    });

    if let Some(status) = status {
        apply_terminal_state(job, &status);
        events.item(&status);
        emit_progress(job, context.pace, events);
    }
}

/// Writes the temporary file, with as many attempts as the plan allows.
/// Returns the file it was made from.
fn encode<E: MediaEncoder + ?Sized, V: BatchEvents>(
    index: usize,
    plan: &EncodePlan,
    context: &ProcessContext<'_, E, V>,
    on_progress: &(dyn Fn(f32) + Sync),
) -> Result<Fingerprint, String> {
    let original = Fingerprint::of(&plan.input)
        .map_err(|error| format!("Could not read the original: {error}"))?;
    // It is how a restart recognises the original, wherever it is by then.
    if plan.input_file.is_some_and(|planned| planned != original) {
        return Err(ORIGINAL_CHANGED.into());
    }
    let duration = match plan.media_type {
        BatchMediaType::Video => context.encoder.probe_duration(&plan.input),
        BatchMediaType::Image => None,
    };
    context.pace.set_seconds(index, duration.unwrap_or(0.0));

    let video_plan = plan
        .resolved_backend
        .map(|resolved_backend| VideoEncodingPlan {
            resolved_backend,
            attempts: plan.attempts.clone(),
        });
    let mut attempted = HashSet::new();
    let mut current = 0usize;
    let mut fallback_reason: Option<String> = None;
    loop {
        let Some(attempt) = plan.attempts.get(current) else {
            return Err("No encoding attempt was configured.".into());
        };
        if let Some(status) = update_item(context.job, index, |item| {
            if plan.media_type == BatchMediaType::Video {
                item.encoder_backend = Some(attempt.backend);
            }
            item.fallback_reason = fallback_reason.clone();
        }) {
            context.events.item(&status);
        }

        let gate = attempt.backend.is_hardware().then(|| {
            context
                .hardware_gate
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
        });
        let result = context.encoder.encode(EncodeRequest {
            input: &plan.input,
            output: &plan.temp_output,
            input_flags: &attempt.input_flags,
            output_flags: &attempt.output_flags,
            total_duration: duration,
            cancel: context.cancel,
            on_progress,
        });
        drop(gate);

        let Err(error) = result else {
            return Ok(original);
        };
        attempted.insert(current);
        let next = video_plan
            .as_ref()
            .and_then(|video| next_attempt_index(video, current, &error, &attempted));
        let Some(next) = next else {
            return Err(error);
        };
        fallback_reason = Some(format!(
            "{} failed; retried with {}: {}",
            backend_label(attempt.backend),
            backend_label(plan.attempts[next].backend),
            concise_error(&error)
        ));
        let _ = fs::remove_file(&plan.temp_output);
        current = next;
    }
}

fn concise_error(error: &str) -> String {
    error
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or(error)
        .trim()
        .chars()
        .take(240)
        .collect()
}

pub(super) enum ItemOutcome {
    Done {
        output_path: String,
        size_after: u64,
        notes: Vec<String>,
    },
    Skipped {
        reason: String,
    },
}

/// Verifies the temp file, applies the savings rules, then puts it in place.
/// The original is only removed once the replacement is proven good.
fn finalize_output<E: MediaEncoder + ?Sized, V: BatchEvents>(
    index: usize,
    plan: &EncodePlan,
    original: Fingerprint,
    context: &ProcessContext<'_, E, V>,
) -> Result<ItemOutcome, String> {
    let (settings, encoder) = (context.settings, context.encoder);
    let mut size_after = fs::metadata(&plan.temp_output)
        .map_err(|e| format!("Converted file missing: {e}"))?
        .len();
    if size_after == 0 {
        let _ = fs::remove_file(&plan.temp_output);
        return Err("Converted file is empty.".into());
    }

    // ffmpeg writes no EXIF for stills, so the block is carried over by hand.
    // Done before the size rules so the saving reported to the user counts it,
    // A rewrite error is fatal when metadata preservation was requested. A
    // source without EXIF is still valid and returns Ok(false).
    if plan.media_type == BatchMediaType::Image && settings.image.keep_metadata {
        crate::metadata::copy_exif(&plan.input, &plan.temp_output)
            .map_err(|error| format!("Could not preserve image metadata: {error}"))?;
        size_after = fs::metadata(&plan.temp_output)
            .map_err(|e| format!("Converted file missing after metadata copy: {e}"))?
            .len();
    }

    if plan.media_type == BatchMediaType::Video
        && encoder.probe_duration(&plan.temp_output).is_none()
    {
        let _ = fs::remove_file(&plan.temp_output);
        return Err("Converted video could not be read back.".into());
    }

    let size_before = fs::metadata(&plan.input).map(|m| m.len()).unwrap_or(0);
    if let Some(reason) = savings_rejection(size_before, size_after, settings) {
        let _ = fs::remove_file(&plan.temp_output);
        return Ok(ItemOutcome::Skipped { reason });
    }

    if settings.preserve_timestamps {
        if let Ok(snapshot) = read_timestamps(&plan.input) {
            let _ = apply_timestamps(&plan.temp_output, &snapshot);
        }
    }

    let has_changed = |target: &PathBuf| {
        let planned = plan.overwritten_file;
        target.exists() && planned.is_some_and(|planned| !planned.matches(target))
    };
    if plan.overwritten_target.as_ref().is_some_and(has_changed) {
        return Err("The file to overwrite has changed, so it was left as it is.".into());
    }

    // Before anyone else can reach it.
    let converted_file = Fingerprint::of(&plan.temp_output)
        .map_err(|error| format!("Converted file missing: {error}"))?;
    let result = Publication {
        temporary: plan.temp_output.clone(),
        wanted: plan.final_output.clone(),
        file: converted_file,
    };
    context.record(index, plan.replaces_files(), Some(result))?;
    if !plan.replace_original {
        let published = if plan.overwritten_target.is_some() {
            fs::rename(&plan.temp_output, &plan.final_output).map(|()| plan.final_output.clone())
        } else {
            move_to_name(&plan.temp_output, &plan.final_output)
        };
        let output = published
            .map_err(|e| format!("Could not write {}: {e}", plan.final_output.display()))?;
        return Ok(ItemOutcome::Done {
            output_path: output.to_string_lossy().to_string(),
            size_after,
            notes: Vec::new(),
        });
    }

    let backup_path = if plan.backup {
        let path = backup_path_for(&plan.input);
        if let Some(parent) = path.parent() {
            backups::create(parent).map_err(|e| format!("Cannot create backup folder: {e}"))?;
        }
        copy_file_preserve(&plan.input, &path)
            .map_err(|e| format!("Could not back up the original: {e}"))?;
        Some(path)
    } else {
        None
    };

    let target_backup_path = if let Some(target) = &plan.overwritten_target {
        let path = backup_path_for(target);
        if let Some(parent) = path.parent() {
            if let Err(error) = backups::create(parent) {
                if let Some(backup) = &backup_path {
                    let _ = fs::remove_file(backup);
                }
                return Err(format!("Cannot create target backup folder: {error}"));
            }
        }
        if let Err(error) = copy_file_preserve(target, &path) {
            if let Some(backup) = &backup_path {
                let _ = fs::remove_file(backup);
            }
            return Err(format!("Could not back up the existing output: {error}"));
        }
        Some(path)
    } else {
        None
    };

    // The original is moved aside, never deleted outright: until the converted
    // file is in place there has to be a copy on disk to put back. Deleting
    // first left a window where a failing rename lost the file for good.
    let displaced = displaced_path_for(&plan.input);
    let give_up = |error: String| {
        for leftover in [
            Some(&plan.temp_output),
            backup_path.as_ref(),
            target_backup_path.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            let _ = remove_file(leftover);
        }
        error
    };
    if let Err(error) = rename_once_free(&plan.input, &displaced) {
        return Err(give_up(format!(
            "Could not move the original aside: {error}"
        )));
    }
    // From here on the original has to return whatever happens.
    let put_back = |displaced: &Path, place: &Path, reason: String| {
        move_to_name(displaced, place).map_err(|error| {
            format!(
                "{reason} The file could not go back either ({error}). It is in {}.",
                displaced.display()
            )
        })?;
        Ok::<String, String>(reason)
    };
    if !original.matches(&displaced) {
        let reason = put_back(&displaced, &plan.input, ORIGINAL_CHANGED.into())?;
        return Err(give_up(reason));
    }

    let displaced_target = if let Some(target) = &plan.overwritten_target {
        let displaced_target = displaced_path_for(target);
        if let Err(error) = rename_once_free(target, &displaced_target) {
            let reason = format!("Could not move the existing output aside: {error}");
            let reason = put_back(&displaced, &plan.input, reason)?;
            return Err(give_up(reason));
        }
        Some(displaced_target)
    } else {
        None
    };

    let output = match move_to_name(&plan.temp_output, &plan.final_output) {
        Ok(output) => output,
        Err(error) => {
            let mut reason = format!("Could not replace the original: {error}");
            if let (Some(target), Some(displaced_target)) =
                (&plan.overwritten_target, &displaced_target)
            {
                reason = put_back(displaced_target, target, reason)?;
            }
            let reason = put_back(&displaced, &plan.input, reason)?;
            return Err(give_up(reason));
        }
    };

    let _ = remove_file(&displaced);
    if let Some(displaced_target) = &displaced_target {
        let _ = remove_file(displaced_target);
    }

    let of_the_original = backup_path.map(|backup| replacement(&backup, &plan.input, &output));
    let of_the_target = plan
        .overwritten_target
        .as_ref()
        .zip(target_backup_path)
        .map(|(target, backup)| replacement(&backup, target, &output));
    let replacements = of_the_original.into_iter().chain(of_the_target);
    context.add_replacements(replacements.map(|done| BatchReplacement {
        converted_file: Some(converted_file),
        ..done
    }));

    Ok(ItemOutcome::Done {
        output_path: output.to_string_lossy().to_string(),
        size_after,
        notes: Vec::new(),
    })
}

pub(super) fn replacement(backup: &Path, original: &Path, converted: &Path) -> BatchReplacement {
    BatchReplacement {
        backup_path: backup.to_string_lossy().to_string(),
        original_path: original.to_string_lossy().to_string(),
        converted_path: converted.to_string_lossy().to_string(),
        converted_file: None,
        note: None,
    }
}

/// How a file that was not done when the app died goes on.
pub enum Interrupted {
    /// The original is where it was.
    StartOver,
    /// The converted file is in its place. Converting that one would lose
    /// quality, and the way back to the original.
    Finished {
        output: PathBuf,
        replacements: Vec<BatchReplacement>,
    },
    /// Neither. Nothing was touched.
    SourceChanged,
}

/// Undoes, or takes as done, what [`finalize_output`] left halfway. The
/// original never stays hidden, whether there is a backup or not.
///
/// 0.2.0 did not write down which items it was working on, nor `result`, and
/// all it said about the original is `size_before`.
pub fn take_up_again(
    plan: &EncodePlan,
    size_before: u64,
    result: Option<&Publication>,
) -> Interrupted {
    let is_original = |path: &Path| match plan.input_file {
        Some(file) => file.matches(path),
        None => fs::metadata(path).is_ok_and(|file| file.len() == size_before),
    };
    // 0.2.0 did not say what the file to overwrite was like, but it always made
    // a backup of it a moment before touching it.
    let old_target = plan.overwritten_file.or_else(|| {
        let backup = newest_backup(plan.overwritten_target.as_ref()?)?;
        Fingerprint::of(&backup).ok()
    });
    let is_old_target = |path: &Path| old_target.is_some_and(|file| file.matches(path));
    let published = result.and_then(Publication::find);
    if !plan.replace_original {
        return published.map_or(Interrupted::StartOver, |output| Interrupted::Finished {
            output,
            replacements: Vec::new(),
        });
    }
    if is_original(&plan.input) {
        return Interrupted::StartOver;
    }

    // Until it takes the place of the original, the result is in the temporary
    // file, and what has the final name is something else.
    let is_in_place = plan.final_output.is_file()
        && !is_old_target(&plan.final_output)
        && !plan.temp_output.exists();
    if published.is_some() || is_in_place {
        let backup = keep_original(&plan.input, is_original);
        // It is only hidden in the middle of a replacement.
        let target = plan.overwritten_target.as_ref();
        let is_target_hidden =
            || target.is_some_and(|target| find_displaced(target, is_old_target).is_some());
        if backup.is_none() && published.is_none() && !is_target_hidden() {
            return Interrupted::SourceChanged;
        }
        let of_the_target = plan
            .overwritten_target
            .as_ref()
            .and_then(|target| Some((keep_original(target, is_old_target)?, target)));
        // Otherwise it stays unknown: the result may have ended under another
        // name, and undo must not delete a file that is not ours.
        let converted_file = published.as_ref().and(result).map(|result| result.file);
        let output = published.unwrap_or_else(|| plan.final_output.clone());
        let replaced = backup.map(|backup| (backup, &plan.input));
        let replacements = replaced
            .into_iter()
            .chain(of_the_target)
            .map(|(backup, original)| BatchReplacement {
                converted_file,
                ..replacement(&backup, original, &output)
            })
            .collect();
        return Interrupted::Finished {
            output,
            replacements,
        };
    }

    if let Some(target) = &plan.overwritten_target {
        put_back(target, is_old_target);
    }
    put_back(&plan.input, is_original);
    if is_original(&plan.input) {
        Interrupted::StartOver
    } else {
        Interrupted::SourceChanged
    }
}

/// The way back to an original whose place is taken by the result. If it was
/// still hidden and has no backup, it becomes one.
///
/// Any other file that is hidden under its name was left by an older job:
/// undoing must not bring that one back.
fn keep_original(original: &Path, is_it: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let backup = find_backup(original, &is_it);
    let Some(displaced) = find_displaced(original, &is_it) else {
        return backup;
    };
    let same =
        |backup: &PathBuf| Fingerprint::of(&displaced).is_ok_and(|file| file.matches(backup));
    if let Some(backup) = backup.filter(same) {
        let _ = remove_file(&displaced);
        return Some(backup);
    }
    let place = backup_path_for(original);
    let kept = place
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| rename_new(&displaced, &place));
    match kept {
        Ok(()) => Some(place),
        Err(_) => {
            // At least where it can be seen.
            return_to(&displaced, original);
            None
        }
    }
}

/// Never on top of another file: beside it, if the name was taken.
fn put_back(original: &Path, is_it: impl Fn(&Path) -> bool) {
    if is_it(original) {
        return;
    }
    let displaced = find_displaced(original, &is_it);
    // A backup can belong to an earlier job.
    let backup = || find_backup(original, &is_it).filter(|_| !original.exists());
    // Someone may have edited it a moment before it was set aside. Better a
    // version that nobody expected in sight than the only one hidden.
    let unknown = || find_displaced(original, |_| true);
    if let Some(copy) = displaced.or_else(backup).or_else(unknown) {
        return_to(&copy, original);
    }
}

fn return_to(copy: &Path, original: &Path) {
    if let Err(error) = move_to_name(copy, original) {
        eprintln!(
            "[QMO][batch] Could not put {} back: {error}",
            original.display()
        );
    }
}

/// Set aside by a replacement that was under way.
fn find_displaced(original: &Path, is_it: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    newest_file(&[original.parent()?.to_path_buf()], |name, path| {
        let rest = name.strip_prefix(REPLACING_PREFIX);
        let rest = rest.and_then(|rest| rest.get(STAMP_LENGTH..)?.strip_prefix('-'));
        rest.is_some_and(|name| is_named_after(&stem_of(Path::new(name)), path, original))
            && is_it(path)
    })
}

fn find_backup(original: &Path, is_it: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    newest_file(&backups::all_beside(original.parent()?), |_, path| {
        is_backup_of(path, original) && is_it(path)
    })
}

fn newest_backup(original: &Path) -> Option<PathBuf> {
    find_backup(original, |_| true)
}

fn is_backup_of(path: &Path, original: &Path) -> bool {
    let stem = stem_of(path);
    let end = stem.len().checked_sub(STAMP_LENGTH + 1);
    let stem = end.and_then(|end| stem.get(..end));
    stem.is_some_and(|stem| is_named_after(stem, path, original))
}

/// `stem` is what the name of `copy` says about its original. Very long ones
/// were shortened to make room for the date.
fn is_named_after(stem: &str, copy: &Path, original: &Path) -> bool {
    const LONG: usize = 100;
    let whole = stem_of(original);
    copy.extension() == original.extension()
        && (stem == whole || (stem.len() >= LONG && whole.starts_with(stem)))
}

fn stem_of(path: &Path) -> String {
    let stem = path.file_stem().unwrap_or_default();
    stem.to_string_lossy().into_owned()
}

/// Of files whose names only differ in the date.
fn newest_file(folders: &[PathBuf], is_it: impl Fn(&str, &Path) -> bool) -> Option<PathBuf> {
    folders
        .iter()
        .filter_map(|folder| fs::read_dir(folder).ok())
        .flatten()
        .filter_map(Result::ok)
        .filter(|entry| is_it(&entry.file_name().to_string_lossy(), &entry.path()))
        .map(|entry| entry.path())
        .max_by_key(|path| path.file_name().map(ToOwned::to_owned))
}

/// Something may have taken the name while ffmpeg worked. Then the file gets a
/// free one. Returns where it is.
fn move_to_name(from: &Path, wanted: &Path) -> std::io::Result<PathBuf> {
    let names = std::iter::once(wanted.to_path_buf()).chain(names_beside(wanted));
    move_to_free_name(from, names)
}

fn savings_rejection(
    size_before: u64,
    size_after: u64,
    settings: &BatchSettings,
) -> Option<String> {
    if size_before == 0 {
        return None;
    }
    if settings.skip_if_larger && size_after >= size_before {
        return Some("Converted file was not smaller — original kept.".into());
    }
    if let Some(min_pct) = settings.skip_if_savings_below_pct {
        let saved_pct = 100.0 - (size_after as f64 * 100.0 / size_before as f64);
        if saved_pct < min_pct as f64 {
            return Some(format!(
                "Only {saved_pct:.0}% smaller (below the {min_pct}% threshold) — original kept."
            ));
        }
    }
    None
}

/// Of the date in the names of backups and displaced files.
const STAMP_LENGTH: usize = "20260827_100000_000000000".len();
const ORIGINAL_CHANGED: &str =
    "The original changed while it was being converted, so it was left as it is.";

/// Hidden sibling that holds the original while its replacement is put in
/// place. Same folder, so the move is a rename and cannot half-succeed.
pub(super) fn displaced_path_for(source: &Path) -> PathBuf {
    let stamp = chrono::Local::now().format("%Y%m%d_%H%M%S_%f");
    source.with_file_name(prefixed_name(
        &format!("{REPLACING_PREFIX}{stamp}-"),
        source,
    ))
}

/// Where a conversion keeps the original that it replaces.
pub fn backup_dir(source: &Path) -> PathBuf {
    backups::folder_for(source, None)
}

pub fn backup_path_for(source: &Path) -> PathBuf {
    backup_dir(source).join(backup_file_name(source))
}

fn update_item<F>(job: &Mutex<BatchJobStatus>, index: usize, apply: F) -> Option<BatchItemStatus>
where
    F: FnOnce(&mut BatchItemStatus),
{
    let mut guard = job.lock().ok()?;
    let item = guard.items.get_mut(index)?;
    apply(item);
    Some(item.clone())
}

/// Counters are derived from the item that just reached a terminal state.
fn apply_terminal_state(job: &Mutex<BatchJobStatus>, status: &BatchItemStatus) {
    let Ok(mut guard) = job.lock() else {
        return;
    };
    match status.state {
        BatchItemState::Done => {
            guard.done += 1;
            guard.bytes_before += status.size_before;
            guard.bytes_after += status.size_after.unwrap_or(status.size_before);
        }
        BatchItemState::Skipped => guard.skipped += 1,
        BatchItemState::Failed => guard.failed += 1,
        _ => {}
    }
}

fn recalculate_terminal_state(guard: &mut BatchJobStatus) {
    let mut done = 0;
    let mut failed = 0;
    let mut skipped = 0;
    let mut bytes_before = 0;
    let mut bytes_after = 0;
    for item in &guard.items {
        match item.state {
            BatchItemState::Done => {
                done += 1;
                bytes_before += item.size_before;
                bytes_after += item.size_after.unwrap_or(item.size_before);
            }
            BatchItemState::Failed => failed += 1,
            BatchItemState::Skipped => skipped += 1,
            _ => {}
        }
    }
    guard.done = done;
    guard.failed = failed;
    guard.skipped = skipped;
    guard.bytes_before = bytes_before;
    guard.bytes_after = bytes_after;
}

fn emit_progress<V: BatchEvents>(job: &Mutex<BatchJobStatus>, pace: &Pace, events: &V) {
    let summary = job.lock().ok().map(|mut guard| {
        pace.update(&mut guard);
        guard.summary()
    });
    if let Some(summary) = summary {
        events.progress(&summary);
    }
}

fn finish_job<V: BatchEvents>(job: &Mutex<BatchJobStatus>, cancel: &AtomicBool, events: &V) {
    let cancelled = cancel.load(Ordering::Relaxed);
    close(job, cancelled, events, |item| {
        // Without a cancellation there is nothing left to do.
        if cancelled {
            item.state = BatchItemState::Cancelled;
        }
    });
}

/// Ends a job that cannot run, or that broke halfway.
pub fn fail_job<V: BatchEvents>(job: &Mutex<BatchJobStatus>, reason: &str, events: &V) {
    close(job, false, events, |item| {
        item.state = BatchItemState::Failed;
        item.error = Some(reason.to_string());
    });
}

/// Ends a job that was discarded while it waited for its disk.
pub fn cancel_rest(job: &mut BatchJobStatus) {
    recalculate_terminal_state(job);
    end(job, true, |item| item.state = BatchItemState::Cancelled);
}

fn close<V: BatchEvents>(
    job: &Mutex<BatchJobStatus>,
    cancelled: bool,
    events: &V,
    unfinished: impl Fn(&mut BatchItemStatus),
) {
    let snapshot = {
        let mut guard = job.lock().unwrap_or_else(PoisonError::into_inner);
        end(&mut guard, cancelled, unfinished);
        guard.clone()
    };

    events.progress(&snapshot.summary());
    events.done(&snapshot);
}

/// `unfinished` decides what becomes of the items that did not get to the end.
fn end(job: &mut BatchJobStatus, cancelled: bool, unfinished: impl Fn(&mut BatchItemStatus)) {
    job.running = false;
    job.queued = false;
    job.cancelled = cancelled;
    job.speed = None;
    job.seconds_left = None;
    job.finished_at = Some(chrono::Local::now().to_rfc3339());
    for item in job.items.iter_mut().filter(|item| !item.state.is_over()) {
        unfinished(item);
    }
    let failed = |item: &&BatchItemStatus| item.state == BatchItemState::Failed;
    job.failed = job.items.iter().filter(failed).count();
    if !cancelled {
        job.progress = 1.0;
    }
}

fn wait_for_folder<V: BatchEvents>(job: &Mutex<BatchJobStatus>, folder: &Path, events: &V) {
    let snapshot = {
        let mut guard = job.lock().unwrap_or_else(PoisonError::into_inner);
        guard.queued = true;
        guard.waiting_for = Some(folder.to_string_lossy().into_owned());
        guard.speed = None;
        guard.seconds_left = None;
        guard.clone()
    };
    events.waiting(&snapshot);
    events.progress(&snapshot.summary());
}

pub fn new_job_status(
    job_id: String,
    items: Vec<BatchItemStatus>,
    output_dir: Option<String>,
    replaces_originals: bool,
) -> BatchJobStatus {
    BatchJobStatus {
        job_id,
        kind: JobKind::Convert,
        running: true,
        queued: false,
        progress: 0.0,
        speed: None,
        seconds_left: None,
        cancelled: false,
        total: items.len(),
        done: 0,
        failed: 0,
        skipped: 0,
        bytes_before: 0,
        bytes_after: 0,
        started_at: chrono::Local::now().to_rfc3339(),
        finished_at: None,
        output_dir,
        replaces_originals,
        items,
        replacements: Vec::new(),
        finalized: false,
        workspace_id: None,
        workspace_root: None,
        settings: None,
        waiting_for: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::batch::{ConflictPolicy, ImageFormat, VideoCodec};
    use crate::state::AppState;
    use filetime::FileTime;
    use std::sync::atomic::AtomicU32;

    struct FakeEncoder {
        /// Bytes written for every produced file.
        output_size: usize,
        fail_on: Option<String>,
        /// Fails whenever the flags contain this fragment.
        fail_flag: Option<String>,
        fail_flag_error: Option<String>,
        calls: AtomicU32,
    }

    struct ConcurrencyEncoder {
        active: AtomicUsize,
        max_active: AtomicUsize,
    }

    impl MediaEncoder for ConcurrencyEncoder {
        fn cut(&self, _: &CutRequest, _: CutWork<'_>) -> Result<PreparedCut, CutError> {
            unimplemented!()
        }

        fn probe_duration(&self, _path: &Path) -> Option<f64> {
            Some(1.0)
        }

        fn encode(&self, request: EncodeRequest<'_>) -> Result<(), String> {
            let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
            self.max_active.fetch_max(active, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(30));
            fs::write(request.output, vec![b'x'; 100]).map_err(|error| error.to_string())?;
            self.active.fetch_sub(1, Ordering::SeqCst);
            Ok(())
        }
    }

    impl FakeEncoder {
        fn new(output_size: usize) -> Self {
            Self {
                output_size,
                fail_on: None,
                fail_flag: None,
                fail_flag_error: None,
                calls: AtomicU32::new(0),
            }
        }
    }

    impl MediaEncoder for FakeEncoder {
        fn cut(&self, _: &CutRequest, _: CutWork<'_>) -> Result<PreparedCut, CutError> {
            unimplemented!()
        }

        fn probe_duration(&self, _path: &Path) -> Option<f64> {
            Some(10.0)
        }

        fn encode(&self, request: EncodeRequest<'_>) -> Result<(), String> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            if request.cancel.load(Ordering::Relaxed) {
                return Err(CANCELLED.to_string());
            }
            if let Some(needle) = &self.fail_on {
                if request.input.to_string_lossy().contains(needle.as_str()) {
                    return Err("boom".into());
                }
            }
            if let Some(needle) = &self.fail_flag {
                if request.output_flags.join(" ").contains(needle.as_str()) {
                    return Err(self.fail_flag_error.clone().unwrap_or_else(|| {
                        "Could not write header (incorrect codec parameters?)".into()
                    }));
                }
            }
            (request.on_progress)(0.5);
            fs::write(request.output, vec![b'x'; self.output_size]).map_err(|e| e.to_string())?;
            (request.on_progress)(1.0);
            Ok(())
        }
    }

    #[derive(Default)]
    struct CollectedEvents {
        items: Mutex<Vec<BatchItemStatus>>,
        done: Mutex<Option<BatchJobStatus>>,
    }

    impl BatchEvents for CollectedEvents {
        fn item(&self, item: &BatchItemStatus) {
            self.items.lock().unwrap().push(item.clone());
        }
        fn progress(&self, _summary: &BatchProgressSummary) {}
        fn done(&self, job: &BatchJobStatus) {
            *self.done.lock().unwrap() = Some(job.clone());
        }
    }

    fn write_source(dir: &Path, name: &str, size: usize) -> String {
        let path = dir.join(name);
        fs::write(&path, vec![b'a'; size]).unwrap();
        path.to_string_lossy().to_string()
    }

    fn image_settings(output: OutputMode) -> BatchSettings {
        BatchSettings {
            output,
            concurrency: 2,
            skip_if_savings_below_pct: None,
            ..BatchSettings::default()
        }
    }

    fn run(
        paths: Vec<String>,
        settings: BatchSettings,
        encoder: FakeEncoder,
        cancel: Arc<AtomicBool>,
    ) -> (BatchJobStatus, Arc<CollectedEvents>) {
        run_with_capabilities(paths, settings, encoder, cancel, &[software_capability()])
    }

    fn run_with_capabilities(
        paths: Vec<String>,
        settings: BatchSettings,
        encoder: FakeEncoder,
        cancel: Arc<AtomicBool>,
        capabilities: &[VideoBackendCapability],
    ) -> (BatchJobStatus, Arc<CollectedEvents>) {
        let plans = plan_items_with_capabilities(&paths, &settings, capabilities, &|_| false);
        let statuses: Vec<BatchItemStatus> =
            plans.iter().map(|planned| planned.status.clone()).collect();
        let job = Arc::new(Mutex::new(new_job_status(
            "job-test".into(),
            statuses,
            None,
            matches!(settings.output, OutputMode::ReplaceOriginal { .. }),
        )));
        let events = Arc::new(CollectedEvents::default());
        run_job(
            Arc::clone(&job),
            plans,
            settings,
            Arc::new(encoder),
            Arc::clone(&events),
            cancel,
        );
        let snapshot = job.lock().unwrap().clone();
        (snapshot, events)
    }

    #[test]
    fn converts_into_a_subfolder_and_aggregates_savings() {
        let dir = tempfile::tempdir().unwrap();
        let a = write_source(dir.path(), "a.jpg", 1000);
        let b = write_source(dir.path(), "b.jpg", 1000);

        let (job, events) = run(
            vec![a, b],
            image_settings(OutputMode::Subfolder {
                name: "_optimized".into(),
            }),
            FakeEncoder::new(100),
            Arc::new(AtomicBool::new(false)),
        );

        assert_eq!(job.done, 2);
        assert_eq!(job.failed, 0);
        assert_eq!(job.bytes_before, 2000);
        assert_eq!(job.bytes_after, 200);
        assert!(!job.running);
        assert!(dir.path().join("_optimized/a.jpg").is_file());
        assert!(dir.path().join("_optimized/b.jpg").is_file());
        // Originals untouched.
        assert_eq!(fs::metadata(dir.path().join("a.jpg")).unwrap().len(), 1000);
        assert!(!events.items.lock().unwrap().is_empty());
        assert!(events.done.lock().unwrap().is_some());
    }

    #[test]
    fn keeps_the_original_when_the_result_is_not_smaller() {
        let dir = tempfile::tempdir().unwrap();
        let a = write_source(dir.path(), "a.jpg", 100);

        let (job, _) = run(
            vec![a],
            image_settings(OutputMode::Subfolder {
                name: "_optimized".into(),
            }),
            FakeEncoder::new(500),
            Arc::new(AtomicBool::new(false)),
        );

        assert_eq!(job.skipped, 1);
        assert_eq!(job.done, 0);
        assert!(!dir.path().join("_optimized/a.jpg").exists());
        assert!(no_temp_files(dir.path()));
    }

    #[test]
    fn enforces_the_minimum_savings_threshold() {
        let dir = tempfile::tempdir().unwrap();
        let a = write_source(dir.path(), "a.jpg", 1000);
        let mut settings = image_settings(OutputMode::Subfolder {
            name: "_optimized".into(),
        });
        settings.skip_if_savings_below_pct = Some(50);

        let (job, _) = run(
            vec![a],
            settings,
            FakeEncoder::new(900),
            Arc::new(AtomicBool::new(false)),
        );

        assert_eq!(job.skipped, 1);
        assert!(job.items[0].error.as_deref().unwrap().contains("threshold"));
    }

    #[test]
    fn replacing_originals_backs_them_up_and_records_undo_pairs() {
        let dir = tempfile::tempdir().unwrap();
        let a = write_source(dir.path(), "a.heic", 1000);

        let mut settings = image_settings(OutputMode::ReplaceOriginal {
            backup: true,
            confirmed: true,
        });
        settings.image.format = ImageFormat::Jpeg;

        let (job, _) = run(
            vec![a.clone()],
            settings,
            FakeEncoder::new(200),
            Arc::new(AtomicBool::new(false)),
        );

        assert_eq!(job.done, 1);
        assert!(!Path::new(&a).exists(), "original was replaced");
        assert!(dir.path().join("a.jpg").is_file());
        assert_eq!(job.replacements.len(), 1);
        let replacement = &job.replacements[0];
        assert!(Path::new(&replacement.backup_path).is_file());
        assert_eq!(replacement.original_path, a);
        assert_ne!(replacement.converted_path, replacement.original_path);
    }

    #[test]
    fn replace_and_undo_restore_exact_bytes_and_timestamps() {
        let dir = tempfile::tempdir().unwrap();
        let app_data = tempfile::tempdir().unwrap();
        let source = write_source(dir.path(), "photo.jpg", 1000);
        let original_bytes = fs::read(&source).unwrap();
        let original_time = FileTime::from_unix_time(1_600_000_000, 0);

        let mut state = AppState::new(app_data.path().to_path_buf());
        state.open_folder(dir.path().to_path_buf()).unwrap();
        filetime::set_file_times(&source, original_time, original_time).unwrap();

        let settings = image_settings(OutputMode::ReplaceOriginal {
            backup: true,
            confirmed: true,
        });
        let (job, _) = run(
            vec![source.clone()],
            settings,
            FakeEncoder::new(200),
            Arc::new(AtomicBool::new(false)),
        );

        assert_eq!(job.done, 1);
        assert_eq!(fs::metadata(&source).unwrap().len(), 200);
        let backup_times = read_timestamps(Path::new(&job.replacements[0].backup_path)).unwrap();
        assert_eq!(backup_times.modified, original_time);
        let job = BatchJobStatus {
            workspace_id: state.workspace_id.clone(),
            ..job
        };
        assert_eq!(state.record_batch(&job), Ok(true));
        assert_eq!(state.record_batch(&job), Ok(true));
        assert_eq!(state.undo_stack.len(), 1);
        state.undo_last().unwrap();

        let restored = read_timestamps(Path::new(&source)).unwrap();
        assert_eq!(restored.modified, original_time);
        assert_eq!(fs::read(&source).unwrap(), original_bytes);
        assert!(no_temp_files(dir.path()));
    }

    #[test]
    fn replace_original_rename_keeps_an_existing_target() {
        let dir = tempfile::tempdir().unwrap();
        let source = write_source(dir.path(), "photo.heic", 1000);
        let existing = write_source(dir.path(), "photo.jpg", 700);

        let mut settings = image_settings(OutputMode::ReplaceOriginal {
            backup: true,
            confirmed: true,
        });
        settings.image.format = ImageFormat::Jpeg;
        settings.on_conflict = ConflictPolicy::Rename;

        let (job, _) = run(
            vec![source],
            settings,
            FakeEncoder::new(200),
            Arc::new(AtomicBool::new(false)),
        );

        assert_eq!(job.done, 1);
        assert_eq!(fs::metadata(existing).unwrap().len(), 700);
        assert!(dir.path().join("photo (2).jpg").is_file());
    }

    #[test]
    fn replace_original_skip_keeps_both_files_when_target_exists() {
        let dir = tempfile::tempdir().unwrap();
        let source = write_source(dir.path(), "photo.heic", 1000);
        let existing = write_source(dir.path(), "photo.jpg", 700);

        let mut settings = image_settings(OutputMode::ReplaceOriginal {
            backup: true,
            confirmed: true,
        });
        settings.image.format = ImageFormat::Jpeg;
        settings.on_conflict = ConflictPolicy::Skip;

        let (job, _) = run(
            vec![source.clone()],
            settings,
            FakeEncoder::new(200),
            Arc::new(AtomicBool::new(false)),
        );

        assert_eq!(job.skipped, 1);
        assert_eq!(fs::metadata(source).unwrap().len(), 1000);
        assert_eq!(fs::metadata(existing).unwrap().len(), 700);
    }

    #[test]
    fn replace_original_overwrite_preserves_the_displaced_target_for_undo() {
        let dir = tempfile::tempdir().unwrap();
        let source = write_source(dir.path(), "photo.heic", 1000);
        let existing = write_source(dir.path(), "photo.jpg", 700);

        let mut settings = image_settings(OutputMode::ReplaceOriginal {
            backup: true,
            confirmed: true,
        });
        settings.image.format = ImageFormat::Jpeg;
        settings.on_conflict = ConflictPolicy::Overwrite;

        let (job, _) = run(
            vec![source],
            settings,
            FakeEncoder::new(200),
            Arc::new(AtomicBool::new(false)),
        );

        assert_eq!(job.done, 1);
        assert_eq!(fs::metadata(existing).unwrap().len(), 200);
        assert_eq!(job.replacements.len(), 2);
        let target_backup = job
            .replacements
            .iter()
            .find(|replacement| replacement.original_path.ends_with("photo.jpg"))
            .expect("the overwritten target has its own undo record");
        assert_eq!(fs::metadata(&target_backup.backup_path).unwrap().len(), 700);
    }

    #[test]
    fn a_file_that_changed_while_it_waited_is_left_alone() {
        let settings = image_settings(OutputMode::ReplaceOriginal {
            backup: true,
            confirmed: true,
        });
        let dir = tempfile::tempdir().unwrap();
        let source = write_source(dir.path(), "a.jpg", 1000);
        let plans = plan_items(std::slice::from_ref(&source), &settings);
        fs::write(&source, "edited meanwhile").unwrap();
        let items = plans.iter().map(|plan| plan.status.clone()).collect();
        let job = new_job_status("job".into(), items, None, true);
        let job = Arc::new(Mutex::new(job));
        run_job(
            Arc::clone(&job),
            plans,
            settings,
            Arc::new(FakeEncoder::new(10)),
            Arc::new(CollectedEvents::default()),
            Arc::default(),
        );
        assert_eq!(job.lock().unwrap().failed, 1);
        assert_eq!(fs::read_to_string(&source).unwrap(), "edited meanwhile");
        assert!(no_temp_files(dir.path()));
    }

    /// Something else writes to `arrives_at` while the encoder works.
    struct SharedFolder {
        arrives_at: PathBuf,
    }

    impl MediaEncoder for SharedFolder {
        fn cut(&self, _: &CutRequest, _: CutWork<'_>) -> Result<PreparedCut, CutError> {
            unimplemented!()
        }

        fn probe_duration(&self, _path: &Path) -> Option<f64> {
            Some(1.0)
        }

        fn encode(&self, request: EncodeRequest<'_>) -> Result<(), String> {
            fs::write(request.output, "converted").unwrap();
            fs::write(&self.arrives_at, "arrived meanwhile").unwrap();
            Ok(())
        }
    }

    fn run_in_a_shared_folder(
        source: &str,
        settings: BatchSettings,
        arrives_at: &Path,
    ) -> BatchJobStatus {
        let encoder = SharedFolder {
            arrives_at: arrives_at.to_path_buf(),
        };
        let plans = plan_items(&[source.to_string()], &settings);
        let items = plans.iter().map(|plan| plan.status.clone()).collect();
        let job = new_job_status("job".into(), items, None, true);
        let job = Arc::new(Mutex::new(job));
        run_job(
            Arc::clone(&job),
            plans,
            settings,
            Arc::new(encoder),
            Arc::new(CollectedEvents::default()),
            Arc::default(),
        );
        let job = job.lock().unwrap().clone();
        job
    }

    #[test]
    fn a_file_that_takes_the_name_meanwhile_is_kept() {
        for replaces in [true, false] {
            for policy in [ConflictPolicy::Rename, ConflictPolicy::Overwrite] {
                let dir = tempfile::tempdir().unwrap();
                let source = write_source(dir.path(), "a.png", 5000);
                let mut settings = image_settings(if replaces {
                    OutputMode::ReplaceOriginal {
                        backup: true,
                        confirmed: true,
                    }
                } else {
                    OutputMode::CustomFolder {
                        path: dir.path().join("out").to_string_lossy().into_owned(),
                    }
                });
                settings.image.format = ImageFormat::Jpeg;
                settings.on_conflict = policy;
                let folder = dir.path().join(if replaces { "" } else { "out" });
                let wanted = folder.join("a.jpg");

                let job = run_in_a_shared_folder(&source, settings, &wanted);

                assert_eq!(job.done, 1, "{:?}", job.items[0].error);
                let read = |path: &Path| fs::read_to_string(path).unwrap();
                assert_eq!(read(&wanted), "arrived meanwhile");
                let output = folder.join("a (2).jpg");
                assert_eq!(read(&output), "converted");
                let output = output.to_string_lossy().into_owned();
                assert_eq!(job.items[0].output_path.as_ref(), Some(&output));
                if replaces {
                    assert_eq!(job.replacements[0].converted_path, output);
                }
            }
        }
    }

    #[test]
    fn a_file_that_was_there_is_overwritten_only_if_the_user_chose_to() {
        let dir = tempfile::tempdir().unwrap();
        let source = write_source(dir.path(), "a.png", 1000);
        let out = dir.path().join("out");
        fs::create_dir(&out).unwrap();
        write_source(&out, "a.jpg", 700);
        let mut settings = image_settings(OutputMode::CustomFolder {
            path: out.to_string_lossy().into_owned(),
        });
        settings.image.format = ImageFormat::Jpeg;
        settings.on_conflict = ConflictPolicy::Overwrite;
        let (job, _) = run(
            vec![source],
            settings,
            FakeEncoder::new(200),
            Arc::default(),
        );
        assert_eq!(job.done, 1);
        assert_eq!(fs::metadata(out.join("a.jpg")).unwrap().len(), 200);
        assert_eq!(fs::read_dir(out).unwrap().count(), 1);
    }

    /// Without a backup there would be no copy of the new contents.
    #[test]
    fn an_original_that_changes_meanwhile_is_not_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let source = write_source(dir.path(), "a.jpg", 5000);
        let mut settings = image_settings(OutputMode::ReplaceOriginal {
            backup: false,
            confirmed: true,
        });
        settings.image.format = ImageFormat::Jpeg;
        let job = run_in_a_shared_folder(&source, settings, Path::new(&source));
        assert_eq!(job.failed, 1);
        assert_eq!(fs::read_to_string(source).unwrap(), "arrived meanwhile");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn refuses_to_replace_without_confirmation() {
        let dir = tempfile::tempdir().unwrap();
        let a = write_source(dir.path(), "a.jpg", 1000);

        let (job, _) = run(
            vec![a.clone()],
            image_settings(OutputMode::ReplaceOriginal {
                backup: true,
                confirmed: false,
            }),
            FakeEncoder::new(200),
            Arc::new(AtomicBool::new(false)),
        );

        assert_eq!(job.failed, 1);
        assert_eq!(fs::metadata(&a).unwrap().len(), 1000);
        assert!(job.items[0].error.as_deref().unwrap().contains("confirmed"));
    }

    #[test]
    fn cancelling_leaves_pending_items_cancelled_and_no_temp_files() {
        let dir = tempfile::tempdir().unwrap();
        let paths: Vec<String> = (0..4)
            .map(|n| write_source(dir.path(), &format!("f{n}.jpg"), 1000))
            .collect();

        let cancel = Arc::new(AtomicBool::new(true));
        let (job, _) = run(
            paths.clone(),
            image_settings(OutputMode::Subfolder {
                name: "_optimized".into(),
            }),
            FakeEncoder::new(100),
            cancel,
        );

        assert!(job.cancelled);
        assert_eq!(job.done, 0);
        assert!(job
            .items
            .iter()
            .all(|item| item.state == BatchItemState::Cancelled));
        for path in &paths {
            assert!(Path::new(path).is_file(), "originals survive a cancel");
        }
        assert!(no_temp_files(dir.path()));
    }

    #[test]
    fn a_failed_item_does_not_stop_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let a = write_source(dir.path(), "bad.jpg", 1000);
        let b = write_source(dir.path(), "good.jpg", 1000);

        let mut encoder = FakeEncoder::new(100);
        encoder.fail_on = Some("bad".into());

        let (job, _) = run(
            vec![a, b],
            image_settings(OutputMode::Subfolder {
                name: "_optimized".into(),
            }),
            encoder,
            Arc::new(AtomicBool::new(false)),
        );

        assert_eq!(job.failed, 1);
        assert_eq!(job.done, 1);
        assert!(dir.path().join("_optimized/good.jpg").is_file());
        assert!(no_temp_files(dir.path()));
    }

    #[test]
    fn unsupported_files_fail_without_touching_the_disk() {
        let dir = tempfile::tempdir().unwrap();
        let notes = write_source(dir.path(), "notes.txt", 10);
        let missing = dir.path().join("gone.jpg").to_string_lossy().to_string();

        let (job, _) = run(
            vec![notes, missing],
            image_settings(OutputMode::Subfolder {
                name: "_optimized".into(),
            }),
            FakeEncoder::new(100),
            Arc::new(AtomicBool::new(false)),
        );

        assert_eq!(job.failed, 2);
        assert!(!dir.path().join("_optimized").exists());
    }

    #[test]
    fn conflicting_outputs_get_unique_names() {
        let dir = tempfile::tempdir().unwrap();
        let sub_a = dir.path().join("a");
        let sub_b = dir.path().join("b");
        fs::create_dir_all(&sub_a).unwrap();
        fs::create_dir_all(&sub_b).unwrap();
        let a = write_source(&sub_a, "IMG_1.jpg", 1000);
        let b = write_source(&sub_b, "IMG_1.jpg", 1000);

        let mut settings = image_settings(OutputMode::CustomFolder {
            path: dir.path().join("out").to_string_lossy().to_string(),
        });
        settings.on_conflict = ConflictPolicy::Rename;

        let (job, _) = run(
            vec![a, b],
            settings,
            FakeEncoder::new(100),
            Arc::new(AtomicBool::new(false)),
        );

        assert_eq!(job.done, 2);
        assert!(dir.path().join("out/IMG_1.jpg").is_file());
        assert!(dir.path().join("out/IMG_1 (2).jpg").is_file());
    }

    #[test]
    fn duplicate_overwrite_outputs_fail_instead_of_racing() {
        let dir = tempfile::tempdir().unwrap();
        let sub_a = dir.path().join("a");
        let sub_b = dir.path().join("b");
        fs::create_dir_all(&sub_a).unwrap();
        fs::create_dir_all(&sub_b).unwrap();
        let a = write_source(&sub_a, "IMG_1.jpg", 1000);
        let b = write_source(&sub_b, "IMG_1.jpg", 1000);

        let mut settings = image_settings(OutputMode::CustomFolder {
            path: dir.path().join("out").to_string_lossy().to_string(),
        });
        settings.on_conflict = ConflictPolicy::Overwrite;

        let (job, _) = run(
            vec![a, b],
            settings,
            FakeEncoder::new(100),
            Arc::new(AtomicBool::new(false)),
        );

        assert_eq!(job.done, 1);
        assert_eq!(job.failed, 1);
        assert!(job.items[1]
            .error
            .as_deref()
            .is_some_and(|error| error.contains("same output")));
    }

    #[test]
    fn video_plans_use_the_video_flags() {
        let dir = tempfile::tempdir().unwrap();
        let clip = write_source(dir.path(), "clip.mov", 1000);
        let mut settings = image_settings(OutputMode::Subfolder {
            name: "_optimized".into(),
        });
        settings.video.codec = VideoCodec::H265;

        let plans = plan_items(&[clip], &settings);
        let plan = plans[0].plan.as_ref().unwrap().encode();
        assert_eq!(plan.media_type, BatchMediaType::Video);
        assert!(plan.attempts[0].output_flags.join(" ").contains("libx265"));
        assert_eq!(plan.final_output.extension().unwrap(), "mp4");
    }

    #[test]
    fn files_already_in_the_output_folder_are_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        fs::create_dir_all(&out).unwrap();
        let source = write_source(dir.path(), "a.jpg", 1000);
        let previous_result = write_source(&out, "b.jpg", 1000);

        let (job, _) = run(
            vec![source, previous_result],
            image_settings(OutputMode::CustomFolder {
                path: out.to_string_lossy().to_string(),
            }),
            FakeEncoder::new(100),
            Arc::new(AtomicBool::new(false)),
        );

        assert_eq!(job.done, 1);
        assert_eq!(job.skipped, 1);
        assert!(job.items[1]
            .error
            .as_deref()
            .unwrap()
            .contains("output folder"));
    }

    #[test]
    fn audio_copy_failures_retry_with_aac() {
        let dir = tempfile::tempdir().unwrap();
        let clip = write_source(dir.path(), "clip.mkv", 1000);

        let mut settings = image_settings(OutputMode::Subfolder {
            name: "_optimized".into(),
        });
        settings.video.audio = AudioMode::Copy;

        let mut encoder = FakeEncoder::new(100);
        encoder.fail_flag = Some("-c:a copy".into());

        let (job, _) = run(
            vec![clip],
            settings,
            encoder,
            Arc::new(AtomicBool::new(false)),
        );

        assert_eq!(job.done, 1, "the AAC retry rescued the file");
        assert!(dir.path().join("_optimized/clip.mp4").is_file());
    }

    #[test]
    fn unavailable_gpu_during_encode_falls_back_to_cpu_and_reports_it() {
        let dir = tempfile::tempdir().unwrap();
        let clip = write_source(dir.path(), "clip.mov", 1000);
        let settings = image_settings(OutputMode::Subfolder {
            name: "_optimized".into(),
        });
        let capabilities = [VideoBackendCapability {
            backend: VideoBackend::Nvidia,
            codecs: vec![VideoCodec::H265],
            available: true,
            reason: None,
        }];
        let mut encoder = FakeEncoder::new(100);
        encoder.fail_flag = Some("hevc_nvenc".into());
        encoder.fail_flag_error = Some("No capable devices found".into());

        let (job, _) = run_with_capabilities(
            vec![clip],
            settings,
            encoder,
            Arc::new(AtomicBool::new(false)),
            &capabilities,
        );

        assert_eq!(job.done, 1);
        assert_eq!(job.items[0].encoder_backend, Some(VideoBackend::Software));
        assert!(job.items[0]
            .fallback_reason
            .as_deref()
            .is_some_and(|reason| reason.contains("NVIDIA NVENC")));
    }

    #[test]
    fn hardware_encodes_are_serialized_while_the_job_has_multiple_workers() {
        let dir = tempfile::tempdir().unwrap();
        let paths = vec![
            write_source(dir.path(), "one.mov", 1000),
            write_source(dir.path(), "two.mov", 1000),
        ];
        let mut settings = image_settings(OutputMode::Subfolder {
            name: "_optimized".into(),
        });
        settings.concurrency = 2;
        let capabilities = [VideoBackendCapability {
            backend: VideoBackend::Nvidia,
            codecs: vec![VideoCodec::H265],
            available: true,
            reason: None,
        }];
        let plans = plan_items_with_capabilities(&paths, &settings, &capabilities, &|_| false);
        let statuses = plans.iter().map(|item| item.status.clone()).collect();
        let job = Arc::new(Mutex::new(new_job_status(
            "hardware-concurrency".into(),
            statuses,
            None,
            false,
        )));
        let encoder = Arc::new(ConcurrencyEncoder {
            active: AtomicUsize::new(0),
            max_active: AtomicUsize::new(0),
        });

        run_job(
            Arc::clone(&job),
            plans,
            settings,
            Arc::clone(&encoder),
            Arc::new(CollectedEvents::default()),
            Arc::new(AtomicBool::new(false)),
        );

        assert_eq!(job.lock().unwrap().done, 2);
        assert_eq!(encoder.max_active.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn resumed_jobs_keep_completed_files_and_run_only_pending_plans() {
        let dir = tempfile::tempdir().unwrap();
        let paths = vec![
            write_source(dir.path(), "done.mov", 1000),
            write_source(dir.path(), "pending.mov", 1000),
        ];
        let settings = image_settings(OutputMode::Subfolder {
            name: "_optimized".into(),
        });
        let mut plans = plan_items(&paths, &settings);
        let completed_output = plans[0]
            .plan
            .as_ref()
            .unwrap()
            .encode()
            .final_output
            .clone();
        fs::write(&completed_output, vec![b'd'; 120]).unwrap();
        plans[0].status.state = BatchItemState::Done;
        plans[0].status.progress = 1.0;
        plans[0].status.size_after = Some(120);
        plans[0].plan = None;
        let statuses = plans.iter().map(|item| item.status.clone()).collect();
        let job = Arc::new(Mutex::new(new_job_status(
            "resumed".into(),
            statuses,
            None,
            false,
        )));

        run_job(
            Arc::clone(&job),
            plans,
            settings,
            Arc::new(FakeEncoder::new(100)),
            Arc::new(CollectedEvents::default()),
            Arc::new(AtomicBool::new(false)),
        );

        let snapshot = job.lock().unwrap().clone();
        assert_eq!(snapshot.done, 2);
        assert_eq!(fs::read(completed_output).unwrap(), vec![b'd'; 120]);
    }

    #[test]
    fn unicode_paths_survive_planning_and_conversion() {
        let dir = tempfile::tempdir().unwrap();
        let source = write_source(dir.path(), "vídeo familiar 🎬.mov", 1000);

        let (job, _) = run(
            vec![source],
            image_settings(OutputMode::Subfolder {
                name: "salida ágil".into(),
            }),
            FakeEncoder::new(100),
            Arc::new(AtomicBool::new(false)),
        );

        assert_eq!(job.done, 1);
        assert!(dir
            .path()
            .join("salida ágil/vídeo familiar 🎬.mp4")
            .is_file());
    }

    #[cfg(windows)]
    #[test]
    fn windows_paths_longer_than_260_characters_are_supported() {
        let dir = tempfile::tempdir().unwrap();
        let mut deep = dir.path().to_path_buf();
        while deep.to_string_lossy().len() < 275 {
            deep.push("a-very-long-camera-backup-segment");
        }
        fs::create_dir_all(&deep).unwrap();
        let source = write_source(&deep, "clip.mov", 1000);

        let (job, _) = run(
            vec![source],
            image_settings(OutputMode::Subfolder {
                name: "_optimized".into(),
            }),
            FakeEncoder::new(100),
            Arc::new(AtomicBool::new(false)),
        );

        assert_eq!(job.done, 1, "{:?}", job.items[0].error);
        assert!(deep.join("_optimized/clip.mp4").is_file());
    }

    #[test]
    fn a_real_failure_is_not_retried_forever() {
        let dir = tempfile::tempdir().unwrap();
        let clip = write_source(dir.path(), "clip.mkv", 1000);

        let mut settings = image_settings(OutputMode::Subfolder {
            name: "_optimized".into(),
        });
        settings.video.audio = AudioMode::Copy;

        let mut encoder = FakeEncoder::new(100);
        encoder.fail_on = Some("clip".into());

        let (job, _) = run(
            vec![clip],
            settings,
            encoder,
            Arc::new(AtomicBool::new(false)),
        );

        assert_eq!(job.failed, 1);
        assert!(no_temp_files(dir.path()));
    }

    fn no_temp_files(dir: &Path) -> bool {
        fn walk(dir: &Path) -> bool {
            let Ok(entries) = fs::read_dir(dir) else {
                return true;
            };
            for entry in entries.filter_map(Result::ok) {
                let path = entry.path();
                if path.is_dir() {
                    if !walk(&path) {
                        return false;
                    }
                } else if path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|name| name.starts_with(".qmo-tmp-"))
                {
                    return false;
                }
            }
            true
        }
        walk(dir)
    }
}

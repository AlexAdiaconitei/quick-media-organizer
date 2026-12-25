//! Cuts as items of a job: how they are planned, run and taken up again after
//! the app was closed halfway.

use super::runner::{
    replacement, CutWork, ItemOutcome, ItemPlan, MediaEncoder, PlannedItem, ProcessContext,
};
use super::{BatchItemStatus, BatchMediaType, BatchReplacement};
use crate::cut::{
    CutDestination, CutError, CutOutput, CutRequest, CutWarning, Fingerprint, KeepRange, TrimNote,
    TrimStage,
};
use crate::path_util::{APP_FOLDER_NAME, TRIM_TEMP_PREFIX};
use crate::video::CANCELLED;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

/// One file to write.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CutPlan {
    pub request: CutRequest,
    pub backup_dir: PathBuf,
    /// In the names of its temporary files.
    pub temp_tag: String,
    /// The video that the ranges were chosen on.
    pub source_file: Fingerprint,
}

impl CutPlan {
    pub fn seconds(&self) -> f64 {
        let kept = |range: &KeepRange| range.end_ms.saturating_sub(range.start_ms);
        self.request.keep.iter().map(kept).sum::<u64>() as f64 / 1000.0
    }

    pub fn replaces_original(&self) -> bool {
        matches!(
            self.request.destination,
            CutDestination::ReplaceOriginal { .. }
        )
    }

    fn source(&self) -> &Path {
        Path::new(&self.request.source)
    }

    fn folder(&self) -> PathBuf {
        match &self.request.destination {
            CutDestination::Folder { path } => PathBuf::from(path),
            _ => folder_of(self.source()),
        }
    }
}

/// Every piece of a [`CutOutput::Separate`] request becomes an item of its
/// own, so that one that fails does not take the others with it.
///
/// `album` is the open folder, which receives the original if it is replaced.
pub fn plan(
    request: &CutRequest,
    album: Option<&Path>,
    job_id: &str,
) -> Result<Vec<PlannedItem>, CutError> {
    request.check()?;
    let source = Path::new(&request.source);
    let source_file = Fingerprint::of(source)?;
    let backup_dir = album
        .filter(|album| source.starts_with(album))
        .map_or_else(|| folder_of(source), Path::to_path_buf)
        .join(APP_FOLDER_NAME)
        .join("trim-backups");
    let item = |index: usize, request: CutRequest| {
        let mut status =
            BatchItemStatus::new(&request.source, BatchMediaType::Video, source_file.size);
        if let (CutOutput::Separate, Some(name)) = (request.output, &request.keep[0].name) {
            status.id = format!("{}#{}", request.source, index + 1);
            status.file_name.clone_from(name);
        }
        PlannedItem {
            status,
            plan: Some(ItemPlan::Cut(Box::new(CutPlan {
                request,
                backup_dir: backup_dir.clone(),
                temp_tag: format!("{job_id}-{index}-"),
                source_file,
            }))),
        }
    };
    if request.output == CutOutput::Joined {
        return Ok(vec![item(0, request.clone())]);
    }
    let stem = source.file_stem().unwrap_or_default().to_string_lossy();
    let pieces = request.keep.iter().enumerate();
    Ok(pieces
        .map(|(index, piece)| {
            let named = piece.name.clone().filter(|name| !name.trim().is_empty());
            let piece = KeepRange {
                name: named.or_else(|| Some(format!("{stem}_{:02}", index + 1))),
                ..piece.clone()
            };
            item(
                index,
                CutRequest {
                    keep: vec![piece],
                    ..request.clone()
                },
            )
        })
        .collect())
}

pub(super) fn run<E: MediaEncoder + ?Sized, V>(
    index: usize,
    plan: &CutPlan,
    context: &ProcessContext<'_, E, V>,
    on_progress: &(dyn Fn(f32) + Sync),
) -> Result<ItemOutcome, String> {
    if !plan.source_file.matches(plan.source()) {
        return Err(explain(CutError::SourceChanged));
    }
    context.pace.set_seconds(index, plan.seconds());
    let prepared = context
        .encoder
        .cut(
            &plan.request,
            CutWork {
                backup_dir: &plan.backup_dir,
                temp_tag: &plan.temp_tag,
                cancel: context.cancel,
                on_progress,
            },
        )
        .map_err(explain)?;
    if context.cancel.load(Ordering::Relaxed) {
        return Err(CANCELLED.into());
    }
    let report = prepared.publish().map_err(explain)?;
    let output = report.outputs.first().ok_or("The cut wrote no file.")?;
    let result = Fingerprint::of(output).ok();
    context.add_replacements(report.backup.as_ref().map(|backup| BatchReplacement {
        converted_file: result,
        note: report.note.as_deref().map(text),
        ..replacement(backup, plan.source(), output)
    }));
    Ok(ItemOutcome::Done {
        output_path: text(output),
        size_after: result.map_or(0, |file| file.size),
        notes: report
            .warnings
            .iter()
            .map(|warning| match warning {
                CutWarning::TracksDropped => "action.trimTracksDropped".to_string(),
                CutWarning::GapKept => "action.trimGapKept".to_string(),
            })
            .collect(),
    })
}

/// The key of a message for problems the user can do something about.
fn explain(error: CutError) -> String {
    match error.message_key() {
        Some(key) => key.to_string(),
        None => error.to_string(),
    }
}

/// What to do with a cut that was under way when the app was closed.
pub enum Resume {
    /// Nothing is left of the first attempt.
    StartOver,
    /// It had already taken the place of the original.
    Finished(BatchReplacement),
    /// The video is not the one that was going to be cut.
    SourceChanged,
}

pub fn resume(plan: &CutPlan) -> Resume {
    if plan.source_file.matches(plan.source()) {
        delete_temporaries(plan);
        return Resume::StartOver;
    }
    // From here on nothing is deleted: the original may be halfway, and its
    // note says where.
    match find_finished(plan) {
        Some(done) => Resume::Finished(done),
        None => Resume::SourceChanged,
    }
}

fn delete_temporaries(plan: &CutPlan) {
    let prefix = format!("{TRIM_TEMP_PREFIX}{}", plan.temp_tag);
    let Ok(entries) = fs::read_dir(plan.folder()) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        if entry.file_name().to_string_lossy().starts_with(&prefix) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Cutting again what is already cut would lose the parts for good, so look
/// for the note of a replacement that got to the end.
fn find_finished(plan: &CutPlan) -> Option<BatchReplacement> {
    if !plan.replaces_original() {
        return None;
    }
    let beside = folder_of(plan.source())
        .join(APP_FOLDER_NAME)
        .join("trim-backups");
    let source = std::path::absolute(plan.source()).ok()?;
    let finished = |path: &Path| {
        let folder = path.parent()?;
        let note = TrimNote::read(path).ok()?;
        let is_this_one = note.original_file == plan.source_file
            && note.path_of(folder, &note.original) == source
            && note.stage_on_disk(folder) == TrimStage::Replaced;
        is_this_one.then(|| BatchReplacement {
            converted_file: Some(note.result_file),
            note: Some(text(path)),
            ..replacement(
                &note.path_of(folder, &note.backup),
                plan.source(),
                &note.path_of(folder, &note.output),
            )
        })
    };
    [plan.backup_dir.clone(), beside]
        .into_iter()
        .filter_map(|folder| fs::read_dir(folder).ok())
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| TrimNote::is_note(path))
        .find_map(|path| finished(&path))
}

fn folder_of(file: &Path) -> PathBuf {
    file.parent().unwrap_or(Path::new(".")).to_path_buf()
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

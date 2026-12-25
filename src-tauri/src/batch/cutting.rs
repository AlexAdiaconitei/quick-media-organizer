//! Cuts as items of a job: how they are planned, run and taken up again after
//! the app was closed halfway.

use super::runner::{
    replacement, BatchEvents, CutWork, ItemOutcome, ItemPlan, MediaEncoder, PlannedItem,
    ProcessContext,
};
use super::{BatchItemStatus, BatchMediaType, BatchReplacement};
use crate::backups;
use crate::cut::{
    CutDestination, CutError, CutOutput, CutRequest, CutWarning, Fingerprint, KeepRange,
    Publication, TrimNote, TrimStage,
};
use crate::fs_util::rename_new;
use crate::path_util::TRIM_TEMP_PREFIX;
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

    pub fn source(&self) -> &Path {
        Path::new(&self.request.source)
    }

    /// Where the results go.
    pub fn folder(&self) -> PathBuf {
        match &self.request.destination {
            CutDestination::Folder { path } => PathBuf::from(path),
            _ => folder_of(self.source()),
        }
    }
}

/// Where the original goes if the cut replaces it. `album` is the open folder,
/// which receives the ones of its videos.
pub fn backup_dir(source: &Path, album: Option<&Path>) -> PathBuf {
    backups::folder_for(source, album)
}

/// Every piece of a [`CutOutput::Separate`] request becomes an item of its
/// own, so that one that fails does not take the others with it.
///
/// See [`backup_dir`] for `album`.
pub fn plan(
    request: &CutRequest,
    album: Option<&Path>,
    job_id: &str,
) -> Result<Vec<PlannedItem>, CutError> {
    request.check()?;
    let source = Path::new(&request.source);
    let source_file = Fingerprint::of(source)?;
    let backup_dir = backup_dir(source, album);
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

pub(super) fn run<E: MediaEncoder + ?Sized, V: BatchEvents>(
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
    let result = prepared.seal().map_err(explain)?;
    context.record(index, plan.replaces_original(), Some(result))?;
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
    /// The new file was already there.
    Published(PathBuf),
    /// The video is not the one that was going to be cut.
    SourceChanged,
}

pub fn resume(plan: &CutPlan, result: Option<&Publication>) -> Resume {
    let mut interrupted = None;
    if !plan.source_file.matches(plan.source()) {
        // The original may be halfway, and its note says where.
        interrupted = find_interrupted(plan);
        match &interrupted {
            Some(Halfway::Replaced(done)) => {
                delete_temporaries(plan);
                return Resume::Finished(done.clone());
            }
            Some(Halfway::Aside { backup, note }) if rename_new(backup, plan.source()).is_ok() => {
                let _ = fs::remove_file(note);
            }
            _ => {}
        }
        if !plan.source_file.matches(plan.source()) {
            return Resume::SourceChanged;
        }
    }
    let published = result
        .filter(|_| interrupted.is_none() && !plan.replaces_original())
        .and_then(Publication::find);
    delete_temporaries(plan);
    published.map_or(Resume::StartOver, Resume::Published)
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

enum Halfway {
    /// Cutting again what is already cut would lose the parts for good.
    Replaced(BatchReplacement),
    /// The original has to return.
    Aside { backup: PathBuf, note: PathBuf },
}

/// Looks for the note of a replacement that was under way.
fn find_interrupted(plan: &CutPlan) -> Option<Halfway> {
    if !plan.replaces_original() {
        return None;
    }
    // The folder of the plan is of the version that made it.
    let album = plan.backup_dir.ancestors().nth(2);
    let folders = album
        .map(backups::all_beside)
        .into_iter()
        .chain([
            vec![plan.backup_dir.clone()],
            backups::all_beside(&folder_of(plan.source())),
        ])
        .flatten();
    let source = std::path::absolute(plan.source()).ok()?;
    let halfway = |path: &Path| {
        let folder = path.parent()?;
        let note = TrimNote::read(path).ok()?;
        let is_this_one = note.original_file == plan.source_file
            && note.path_of(folder, &note.original) == source;
        let backup = note.path_of(folder, &note.backup);
        match note.stage_on_disk(folder) {
            _ if !is_this_one => None,
            TrimStage::Replaced => Some(Halfway::Replaced(BatchReplacement {
                converted_file: Some(note.result_file),
                note: Some(text(path)),
                ..replacement(&backup, plan.source(), &note.path_of(folder, &note.output))
            })),
            TrimStage::OriginalAside { .. } => Some(Halfway::Aside {
                backup,
                note: path.to_path_buf(),
            }),
            TrimStage::Untouched | TrimStage::Unclear => None,
        }
    };
    folders
        .filter_map(|folder| fs::read_dir(folder).ok())
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| TrimNote::is_note(path))
        .find_map(|path| halfway(&path))
}

fn folder_of(file: &Path) -> PathBuf {
    file.parent().unwrap_or(Path::new(".")).to_path_buf()
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

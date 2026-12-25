//! What to do, when an album opens, with what an operation that was cut short
//! left in it.
//!
//! Only what is proven to be a leftover gets deleted. A file that may be the
//! only copy of an original is offered to the user and never touched here, and
//! neither is anything where a job that can still go on has files.

use super::claims::LiveJobs;
use super::{
    backup_folders, create, files_in, hide, name_of, remove_if_empty, stamp, FOLDER, OLD_FOLDERS,
};
use crate::cut::{move_to_free_name, names_beside, TrimNote, TrimStage};
use crate::fs_util::{remove_file, rename_new};
use crate::path_util::{
    APP_FOLDER_NAME, BATCH_TEMP_PREFIX, REPLACING_PREFIX, TRIM_TEMP_PREFIX, UNDO_TEMP_PREFIX,
};
use crate::state::AppState;
use crate::storage::{is_inside, same_path};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// A temporary that nobody has written to for this long is not in use.
const QUIET: Duration = Duration::from_secs(10 * 60);
/// Of a note that was still being written.
const NOTE_DRAFT: &str = ".trim.tmp";

#[derive(Default)]
struct Outcome {
    /// Names of the videos whose trim was completed.
    finished: Vec<String>,
    /// Names of those that are back as they were.
    returned: Vec<String>,
    /// Names of the backups whose trim cannot be sorted out.
    unclear: Vec<String>,
    /// To delete once the undo entry is on disk.
    settled_notes: Vec<PathBuf>,
    /// Temporaries that some note still needs.
    kept: Vec<PathBuf>,
    /// There is a note that could not be read, so any of them may be needed.
    keeps_all_trims: bool,
}

/// Settles what is left of interrupted operations in the open album and moves
/// the backups of older versions to where they go now.
pub fn recover(state: &mut AppState) {
    let own = std::mem::take(&mut state.own_files);
    let Some(album) = state.folder_path.clone() else {
        return;
    };
    if own.folders.is_empty() && own.unfinished.is_empty() {
        return;
    }
    let Ok(jobs) = LiveJobs::read(&state.storage) else {
        return;
    };
    let is_free = |app_folder: &Path| {
        app_folder
            .parent()
            .is_some_and(|folder| !jobs.work_in(folder))
    };

    let mut outcome = Outcome::default();
    for app_folder in &own.folders {
        for folder in backup_folders(app_folder) {
            settle_notes(state, &album, &folder, is_free(app_folder), &mut outcome);
        }
    }
    // The note goes once the session knows as much.
    if !outcome.finished.is_empty() && state.save() {
        for note in &outcome.settled_notes {
            let _ = remove_file(note);
        }
    }

    for app_folder in own.folders.iter().filter(|folder| is_free(folder)) {
        bring_together(app_folder);
    }
    if follow_backups(state) {
        state.save();
    }

    let mut to_offer = 0;
    for path in &own.unfinished {
        if path.parent().is_none_or(|folder| jobs.work_in(folder)) {
            continue;
        }
        if original_name(path).is_some() {
            to_offer += 1;
        } else if is_abandoned(path) && !outcome.needs(path) {
            let _ = remove_file(path);
        }
    }
    for app_folder in &own.folders {
        if is_free(app_folder) {
            remove_if_empty(app_folder);
        }
        hide(app_folder);
    }

    if !(outcome.finished.is_empty() && outcome.returned.is_empty()) {
        state.rescan_where_it_is();
        state.save();
    }
    outcome.tell(state, to_offer);
}

impl Outcome {
    fn needs(&self, temporary: &Path) -> bool {
        let is_trim = name_of(temporary).starts_with(TRIM_TEMP_PREFIX);
        (is_trim && self.keeps_all_trims)
            || self
                .kept
                .iter()
                .any(|kept| same_path(&kept.to_string_lossy(), &temporary.to_string_lossy()))
    }

    /// One notice, the most important: the window shows them one at a time.
    fn tell(&self, state: &AppState, to_offer: usize) {
        let notices = &state.storage.notices;
        if let Some(name) = self.unclear.first() {
            notices.add("storage.trimUnclear", &[("name", name.clone())]);
        } else if to_offer > 0 {
            notices.add("storage.originalsFound", &[("count", to_offer.to_string())]);
        } else if let Some(name) = self.returned.first() {
            notices.add("storage.trimReturned", &[("name", name.clone())]);
        } else if let Some(name) = self.finished.first() {
            notices.add("storage.trimFinished", &[("name", name.clone())]);
        }
    }
}

fn settle_notes(
    state: &mut AppState,
    album: &Path,
    folder: &Path,
    is_free: bool,
    outcome: &mut Outcome,
) {
    let mut notes = files_in(folder);
    if is_free {
        for draft in notes
            .iter()
            .filter(|path| name_of(path).ends_with(NOTE_DRAFT) && is_quiet(path))
        {
            let _ = remove_file(draft);
        }
    }
    notes.retain(|path| TrimNote::is_note(path));
    // The history gets them in the order they happened.
    notes.sort_by_cached_key(|path| {
        let name = name_of(path);
        let backup = name.trim_end_matches(".trim.json");
        stamp(backup).unwrap_or_default().to_string()
    });
    for path in notes {
        let Ok(note) = TrimNote::read(&path) else {
            outcome.keeps_all_trims = true;
            outcome.unclear.push(name_of(&path));
            continue;
        };
        let trim = InterruptedTrim::new(note, folder);
        if !is_free {
            outcome.kept.push(trim.temporary);
        } else if trim.is_credible(album, &path) {
            trim.settle(state, path, outcome);
        } else {
            outcome.unclear.push(name_of(&trim.backup));
            outcome.kept.push(trim.temporary);
        }
    }
}

struct InterruptedTrim {
    note: TrimNote,
    folder: PathBuf,
    original: PathBuf,
    backup: PathBuf,
    temporary: PathBuf,
    output: PathBuf,
}

impl InterruptedTrim {
    fn new(note: TrimNote, folder: &Path) -> Self {
        Self {
            original: note.path_of(folder, &note.original),
            backup: note.path_of(folder, &note.backup),
            temporary: note.path_of(folder, &note.temporary),
            output: note.path_of(folder, &note.output),
            folder: folder.to_path_buf(),
            note,
        }
    }

    /// Whether the note speaks of files that a trim could have touched.
    fn is_credible(&self, album: &Path, note: &Path) -> bool {
        let is_in_album = |path: &Path| is_inside(album, &path.to_string_lossy());
        is_in_album(&self.original)
            && is_in_album(&self.output)
            && is_in_album(&self.temporary)
            && name_of(&self.temporary).starts_with(TRIM_TEMP_PREFIX)
            && name_of(&TrimNote::path_for(&self.backup)) == name_of(note)
            && self.backup.parent().map(name_of) == Some(name_of(&self.folder))
    }

    fn settle(self, state: &mut AppState, path: PathBuf, outcome: &mut Outcome) {
        match self.note.stage_on_disk(&self.folder) {
            TrimStage::Untouched => {
                // The original is in its place, so this can only be a second
                // link to it.
                if self.note.original_file.matches(&self.backup) {
                    let _ = remove_file(&self.backup);
                }
                self.delete_temporary();
                let _ = remove_file(&path);
            }
            TrimStage::OriginalAside { result_ready } => {
                if result_ready && rename_new(&self.temporary, &self.output).is_ok() {
                    self.register(state, path, outcome);
                } else if rename_new(&self.backup, &self.original).is_ok() {
                    self.delete_temporary();
                    let _ = remove_file(&path);
                    outcome.returned.push(name_of(&self.original));
                } else {
                    outcome.unclear.push(name_of(&self.backup));
                    outcome.kept.push(self.temporary);
                }
            }
            TrimStage::Replaced => {
                self.delete_temporary();
                self.register(state, path, outcome);
            }
            TrimStage::Unclear => {
                outcome.unclear.push(name_of(&self.backup));
                outcome.kept.push(self.temporary);
            }
        }
    }

    fn delete_temporary(&self) {
        if self.note.result_file.matches(&self.temporary) {
            let _ = remove_file(&self.temporary);
        }
    }

    fn register(&self, state: &mut AppState, path: PathBuf, outcome: &mut Outcome) {
        let backup = self.backup.to_string_lossy();
        let is_known = state
            .undo_stack
            .iter()
            .flat_map(|action| action.moves())
            .any(|pair| same_path(&pair.from, &backup));
        if !is_known {
            state.push_trim(&self.output, &self.backup, &self.original);
        }
        outcome.finished.push(name_of(&self.output));
        outcome.settled_notes.push(path);
    }
}

/// Moves what is in the folders of older versions to the current one. The
/// names are unique, so a history that still says the old place can follow
/// them: see [`follow_backups`].
fn bring_together(app_folder: &Path) {
    // An older version of the app may still use what is there.
    if app_folder.join("session.json").exists() {
        return;
    }
    let target = app_folder.join(FOLDER);
    for old in OLD_FOLDERS {
        for backup in files_in(&app_folder.join(old)) {
            let is_settled = stamp(&name_of(&backup)).is_some()
                && !TrimNote::is_note(&backup)
                && !TrimNote::path_for(&backup).exists();
            if is_settled && create(&target).is_ok() {
                // One that cannot move is still good where it is.
                let _ = rename_new(&backup, &target.join(name_of(&backup)));
            }
        }
    }
}

/// Points the history to the backups that changed folder, now or in a run that
/// ended before saving it.
fn follow_backups(state: &mut AppState) -> bool {
    let mut changed = false;
    let moves = state
        .undo_stack
        .iter_mut()
        .flat_map(|action| action.moves_mut());
    for pair in moves {
        let old = Path::new(&pair.from);
        let Some(folder) = old.parent() else {
            continue;
        };
        let app_folder = folder
            .parent()
            .filter(|app| app.file_name().is_some_and(|name| name == APP_FOLDER_NAME))
            .filter(|_| OLD_FOLDERS.contains(&name_of(folder).as_str()));
        let Some(app_folder) = app_folder else {
            continue;
        };
        let new = app_folder.join(FOLDER).join(name_of(old));
        if !old.exists() && new.is_file() {
            pair.from = new.to_string_lossy().into_owned();
            changed = true;
        }
    }
    changed
}

/// A result that never got its name. The original was never at risk: it is not
/// touched until the result is complete.
fn is_abandoned(path: &Path) -> bool {
    let name = name_of(path);
    let is_ours = |rest: &str| rest.starts_with(|letter: char| letter.is_ascii_digit());
    let known = name.strip_prefix(TRIM_TEMP_PREFIX).is_some_and(is_ours)
        || name
            .strip_prefix(BATCH_TEMP_PREFIX)
            .is_some_and(|rest| is_ours(rest.strip_prefix("move-").unwrap_or(rest)));
    let is_from_this_run = name.contains(&format!("-{}-", std::process::id()));
    known && !is_from_this_run && is_quiet(path)
}

fn is_quiet(path: &Path) -> bool {
    path.metadata()
        .and_then(|metadata| metadata.modified())
        .is_ok_and(|modified| modified.elapsed().is_ok_and(|age| age > QUIET))
}

/// The name that a file set aside by a batch or an undo had. `None` for any
/// other file.
pub(super) fn original_name(path: &Path) -> Option<String> {
    let name = name_of(path);
    let rest = [REPLACING_PREFIX, UNDO_TEMP_PREFIX]
        .iter()
        .find_map(|prefix| name.strip_prefix(prefix))?;
    let (stamp, original) = rest.split_once('-')?;
    let is_stamp = !stamp.is_empty()
        && stamp
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'_');
    (is_stamp && !original.is_empty()).then(|| original.to_string())
}

/// Gives their name back to files of an interrupted operation, or a free one
/// next to it if it is taken. Returns how many of them.
pub fn give_back(state: &mut AppState, paths: &[PathBuf]) -> Result<usize, String> {
    let jobs = LiveJobs::read(&state.storage)?;
    let mut done = 0;
    for path in paths {
        let (Some(name), Some(folder)) = (original_name(path), path.parent()) else {
            continue;
        };
        if jobs.work_in(folder) || !path.is_file() {
            continue;
        }
        let wanted = folder.join(name);
        let names = std::iter::once(wanted.clone()).chain(names_beside(&wanted));
        match move_to_free_name(path, names) {
            Ok(_) => done += 1,
            Err(error) => eprintln!("[QMO] {} stays there: {error}", path.display()),
        }
    }
    if done > 0 {
        state.rescan_where_it_is();
        state.save();
    }
    Ok(done)
}

//! Moving many files as one action: all of them get to their place or all of
//! them go back.
//!
//! What is going to happen is written down before touching any file, in
//! `workspaces/<id>/block.json`. The note goes once the session knows the
//! result, so one that is still there belongs to a block that was cut short,
//! and [`settle`] reverts it.
//!
//! A file whose new name belongs to another file of the block (`a` → `b` and
//! `b` → `a`) first waits under a temporary name. There are two stages, so
//! that existing or not is enough to know where each file is:
//!
//! 1. Parking: those files leave for their temporary names.
//! 2. Placing: every file gets its new name.
//!
//! Reverting goes through the same steps backwards, and can be cut short too.

pub mod names;
mod note;

pub use note::Ledger;

use crate::cut::{move_to_free_name, names_beside, Fingerprint};
use crate::file_locks::FileLocks;
use crate::fs_util::{is_cancelled, is_open_elsewhere, move_once_free, move_watched, remove_file};
use crate::models::PathPair;
use crate::path_util::{prefixed_name, MOVING_PREFIX};
use note::{Note, NotedMove, Stage};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, BufReader, ErrorKind, Read};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy)]
pub struct Step {
    pub done: usize,
    pub total: usize,
    /// How much of the next one is done, from 0 to 1. Only a file that goes to
    /// another disk takes long enough to say.
    pub part: f64,
}

/// Hears of each step before it starts. `false` stops the block.
pub type Watcher<'a> = &'a dyn Fn(Step) -> bool;

/// Why a block could not be done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cause {
    Cancelled,
    /// Another file has this place.
    Taken(PathBuf),
    Missing(PathBuf),
    /// Another program has it open.
    Held(PathBuf),
    Denied(PathBuf),
    NoSpace,
    /// Nothing can be written down, so nothing can start.
    NotSaved,
    Failed(PathBuf, String),
}

impl Cause {
    fn new(error: &io::Error, from: &Path, to: &Path) -> Self {
        match error.kind() {
            _ if is_cancelled(error) => Self::Cancelled,
            _ if is_open_elsewhere(error) => Self::Held(from.into()),
            ErrorKind::AlreadyExists => Self::Taken(to.into()),
            ErrorKind::NotFound => Self::Missing(from.into()),
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => Self::NoSpace,
            ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => {
                Self::Denied(from.into())
            }
            _ => Self::Failed(from.into(), error.to_string()),
        }
    }
}

#[derive(Debug)]
pub struct Failure {
    pub cause: Cause,
    pub reverted: Reverted,
}

/// What reverting a block could not put back. By default, nothing.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Reverted {
    /// Where each file is now, and where it was before.
    pub remains: Vec<(PathBuf, PathBuf)>,
    /// Nowhere to be found: someone else moved or deleted them.
    pub lost: Vec<PathBuf>,
    /// Their disk does not answer. The note stays, to try again later.
    pub is_postponed: bool,
}

/// What became of a block that was cut short.
#[derive(Debug, PartialEq, Eq)]
pub enum Settled {
    /// There was none.
    Nothing,
    /// It had finished.
    WasDone,
    Reverted {
        id: String,
        reverted: Reverted,
    },
}

/// Two spellings of a name are the same file in these systems.
pub fn key(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(any(windows, target_os = "macos")) {
        text.replace('/', "\\").to_lowercase()
    } else {
        text.into_owned()
    }
}

/// Broken links and folders take a name too.
fn is_there(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

/// Does `moves`. The note stays until the caller has saved the result and
/// calls [`Ledger::forget`]. Returns the folders that did not exist.
///
/// After an error everything is as it was, except for what it says.
pub fn run(
    ledger: &Ledger,
    id: &str,
    moves: &[PathPair],
    watch: Watcher,
) -> Result<Vec<PathBuf>, Failure> {
    let refuse = |cause| Failure {
        cause,
        reverted: Reverted::default(),
    };
    let mut note = plan(id, moves).map_err(refuse)?;
    ledger.write(&note).map_err(|_| refuse(Cause::NotSaved))?;
    match carry_out(ledger, &mut note, watch) {
        Ok(()) => Ok(note.created),
        Err(cause) => {
            let reverted = revert(ledger, &mut note);
            if reverted == Reverted::default() {
                ledger.forget();
            }
            Err(Failure { cause, reverted })
        }
    }
}

/// Checks everything that can be known before changing anything.
fn plan(id: &str, moves: &[PathPair]) -> Result<Note, Cause> {
    let sources: HashMap<String, usize> = moves
        .iter()
        .enumerate()
        .map(|(index, pair)| (key(Path::new(&pair.from)), index))
        .collect();
    let stamp = chrono::Local::now().format("%Y%m%d_%H%M%S_%f");
    let mut places = HashSet::new();
    let mut noted = Vec::with_capacity(moves.len());
    for (index, pair) in moves.iter().enumerate() {
        let (from, to) = (PathBuf::from(&pair.from), PathBuf::from(&pair.to));
        let file = Fingerprint::of(&from).map_err(|error| Cause::new(&error, &from, &to))?;
        let place = key(&to);
        let is_vacated = sources.contains_key(&place);
        if (!is_vacated && is_there(&to)) || !places.insert(place) {
            return Err(Cause::Taken(to));
        }
        let parked = is_vacated.then(|| {
            let prefix = format!("{MOVING_PREFIX}{stamp}_{index}-");
            from.with_file_name(prefixed_name(&prefix, &from))
        });
        noted.push(NotedMove {
            from,
            to,
            parked,
            file,
        });
    }
    let needs_parking = noted.iter().any(|file| file.parked.is_some());
    Ok(Note {
        id: id.to_string(),
        stage: if needs_parking {
            Stage::Parking
        } else {
            Stage::Placing
        },
        created: missing_folders(&noted),
        moves: noted,
    })
}

/// The folders that the block has to create, the outer ones first.
fn missing_folders(moves: &[NotedMove]) -> Vec<PathBuf> {
    let mut missing: Vec<PathBuf> = Vec::new();
    let mut seen = HashSet::new();
    for folder in moves.iter().filter_map(|file| file.to.parent()) {
        if !seen.insert(folder) {
            continue;
        }
        let new = folder.ancestors().take_while(|folder| !is_there(folder));
        for folder in new {
            if !missing.iter().any(|known| known == folder) {
                missing.push(folder.to_path_buf());
            }
        }
    }
    missing.sort();
    missing
}

fn carry_out(ledger: &Ledger, note: &mut Note, watch: Watcher) -> Result<(), Cause> {
    let parked = || note.moves.iter().filter(|file| file.parked.is_some());
    let total = note.moves.len() + parked().count();
    let mut done = 0;
    let mut advance = |from: &Path, to: &Path| {
        let watch_part = |part| watch(Step { done, total, part });
        if !watch_part(0.0) {
            return Err(Cause::Cancelled);
        }
        move_watched(from, to, &watch_part).map_err(|error| Cause::new(&error, from, to))?;
        done += 1;
        Ok(())
    };

    for folder in &note.created {
        fs::create_dir_all(folder).map_err(|error| match Cause::new(&error, folder, folder) {
            // Something that is not a folder has its name.
            Cause::Missing(_) => Cause::Failed(folder.clone(), error.to_string()),
            cause => cause,
        })?;
    }
    for file in &note.moves {
        if let Some(parked) = &file.parked {
            advance(&file.from, parked)?;
        }
    }
    if note.stage == Stage::Parking {
        note.stage = Stage::Placing;
        ledger.write(note).map_err(|_| Cause::NotSaved)?;
    }
    for file in note.moves.iter().filter(|file| file.parked.is_none()) {
        advance(&file.from, &file.to)?;
    }
    for file in &note.moves {
        if let Some(parked) = &file.parked {
            advance(parked, &file.to)?;
        }
    }
    watch(Step {
        done: total,
        total,
        part: 0.0,
    });
    Ok(())
}

/// Puts every file back, wherever the block stopped. One that cannot go back
/// does not keep the others from it.
fn revert(ledger: &Ledger, note: &mut Note) -> Reverted {
    let mut reverted = Reverted::default();
    // Those that wait for a place, which are the only ones hidden.
    let mut waiting = Vec::new();
    let mut missing = Vec::new();

    if note.stage == Stage::Placing {
        let mut are_all_parked = true;
        for file in note.moves.iter().rev() {
            let Some(parked) = &file.parked else {
                continue;
            };
            let is_placed = !is_there(parked) && file.is_at(&file.to);
            if is_placed && move_once_free(&file.to, parked).is_err() {
                are_all_parked = false;
            }
        }
        for file in note.moves.iter().rev().filter(|file| file.parked.is_none()) {
            match bring_back(file) {
                Place::Back => {}
                Place::Elsewhere => reverted.remains.push(file.remain_at(&file.to)),
                Place::Unknown => missing.push(file),
            }
        }
        if are_all_parked && note.moves.iter().any(|file| file.parked.is_some()) {
            let stage = std::mem::replace(&mut note.stage, Stage::Parking);
            if ledger.write(note).is_err() {
                note.stage = stage;
            }
        }
    }
    for file in note.moves.iter().rev() {
        match &file.parked {
            Some(parked) if is_there(parked) => {
                if move_once_free(parked, &file.from).is_err() {
                    waiting.push((file, parked));
                }
            }
            Some(_) if file.is_at(&file.from) => {}
            Some(_) if is_there(&file.to) && file.is_at(&file.to) => {
                reverted.remains.push(file.remain_at(&file.to));
            }
            Some(_) => missing.push(file),
            None => {}
        }
    }
    let is_out_of_reach = |file: &&NotedMove| {
        [&file.from, &file.to]
            .iter()
            .any(|path| !can_be_checked(path))
    };
    reverted.is_postponed = missing.iter().any(is_out_of_reach)
        || waiting.iter().any(|(file, _)| is_out_of_reach(file));
    if reverted.is_postponed {
        return Reverted {
            is_postponed: true,
            ..Reverted::default()
        };
    }
    for (file, parked) in waiting {
        let place = settle_somewhere(file, parked);
        reverted.remains.push(file.remain_at(&place));
    }
    reverted.lost = missing.iter().map(|file| file.from.clone()).collect();
    for folder in note.created.iter().rev() {
        // Refuses when something is inside.
        let _ = fs::remove_dir(folder);
    }
    reverted
}

enum Place {
    Back,
    /// Still under its new name.
    Elsewhere,
    Unknown,
}

fn bring_back(file: &NotedMove) -> Place {
    match (is_there(&file.from), is_there(&file.to)) {
        (true, false) => Place::Back,
        // Someone moved ours away and has another file there.
        (false, true) if !file.is_at(&file.to) => Place::Unknown,
        (false, true) => match move_once_free(&file.to, &file.from) {
            Ok(()) => Place::Back,
            Err(_) => Place::Elsewhere,
        },
        (true, true) if file.is_at(&file.from) => {
            // Copied to another disk, but not deleted from this one yet.
            if is_same_content(&file.from, &file.to).unwrap_or(false) {
                let _ = remove_file(&file.to);
            }
            Place::Back
        }
        // Someone else took its place meanwhile.
        (true, true) if file.is_at(&file.to) => Place::Elsewhere,
        (true, true) | (false, false) => Place::Unknown,
    }
}

/// A visible name for a file whose own one is taken: the new one, or another
/// beside the old one. If not even that works, it stays where it is.
fn settle_somewhere(file: &NotedMove, parked: &Path) -> PathBuf {
    if move_once_free(parked, &file.to).is_ok() {
        return file.to.clone();
    }
    move_to_free_name(parked, names_beside(&file.from)).unwrap_or_else(|_| parked.to_path_buf())
}

/// Whether not finding `path` means that it is not there.
fn can_be_checked(path: &Path) -> bool {
    path.ancestors()
        .skip(1)
        .find(|folder| is_there(folder))
        .is_some_and(|folder| folder.read_dir().is_ok())
}

fn is_same_content(one: &Path, other: &Path) -> io::Result<bool> {
    if fs::metadata(one)?.len() != fs::metadata(other)?.len() {
        return Ok(false);
    }
    let (mut one, mut other) = (
        BufReader::new(File::open(one)?).bytes(),
        BufReader::new(File::open(other)?).bytes(),
    );
    loop {
        match (one.next().transpose()?, other.next().transpose()?) {
            (None, None) => return Ok(true),
            (left, right) if left == right => {}
            _ => return Ok(false),
        }
    }
}

/// Finishes with a block that was cut short. `last_block` is the last one that
/// the session knows. The caller has to record what was reverted, save it and
/// call [`Ledger::forget`], unless it is postponed.
///
/// An error is a message for the user, and nothing was changed.
pub fn settle(
    ledger: &Ledger,
    locks: &FileLocks,
    last_block: Option<&str>,
) -> Result<Settled, String> {
    let Some(mut note) = ledger.read()? else {
        return Ok(Settled::Nothing);
    };
    if last_block == Some(&note.id) {
        // If it cannot be deleted, the session still says that it was done.
        ledger.forget();
        return Ok(Settled::WasDone);
    }
    let files: Vec<&PathBuf> = note
        .moves
        .iter()
        .flat_map(|file| [&file.from, &file.to])
        .collect();
    let _claim = locks
        .claim(&[], &files)
        .map_err(|_| "bulk.unsettled".to_string())?;
    drop(files);
    let reverted = revert(ledger, &mut note);
    Ok(Settled::Reverted {
        id: note.id,
        reverted,
    })
}

//! Putting files back where they were. Either all of them return or nothing
//! changes. No file is ever replaced, and the only ones deleted are those the
//! app wrote and nobody has touched since.

use crate::cut::{set_aside, Fingerprint};
use crate::fs_util::move_file_preserve;
use crate::models::PathPair;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq, Eq)]
pub enum RestoreError {
    /// Another file has taken this place meanwhile.
    Taken(PathBuf),
    Failed(String),
}

/// A file the app left in the place of an original, such as a trimmed video.
#[derive(Debug, Clone)]
pub struct Written {
    pub path: PathBuf,
    /// As it was left. Entries of older versions do not know it.
    pub fingerprint: Option<Fingerprint>,
}

impl Written {
    /// Someone may have edited it since, or saved another file with its name.
    fn is_still_ours(&self) -> bool {
        self.fingerprint
            .is_some_and(|fingerprint| fingerprint.matches(&self.path))
    }
}

/// What happens to a file in the place of an original.
#[derive(Debug, Clone, Copy)]
pub enum InTheWay<'a> {
    /// Nothing is undone until the user moves it.
    Blocks,
    /// It gets a free name beside the original. One of these that is still
    /// ours is deleted instead, wherever it is, once every original is back.
    MakesWay(&'a [Written]),
}

/// Runs `moves`. Returns where the files that were in the way are now.
pub fn restore(moves: &[PathPair], in_the_way: InTheWay<'_>) -> Result<Vec<PathBuf>, RestoreError> {
    if let Some(pair) = moves.iter().find(|pair| !is_taken(Path::new(&pair.from))) {
        let error = format!("Undo failed: {} is missing", pair.from);
        return Err(RestoreError::Failed(error));
    }
    let mut done = Undoable::default();
    let mut ours = 0;
    let mut kept = Vec::new();
    if let InTheWay::MakesWay(written) = in_the_way {
        for file in written.iter().filter(|file| file.is_still_ours()) {
            done.move_file(&file.path, &displaced_path(&file.path))?;
        }
        ours = done.0.len();
        for pair in moves {
            let original = Path::new(&pair.to);
            if is_taken(original) {
                kept.push(done.set_aside(original)?);
            }
        }
    }
    // Before moving any of them, so that the usual case changes nothing. The
    // move itself refuses too, for a file that appears in between.
    if let Some(taken) = moves
        .iter()
        .map(|pair| Path::new(&pair.to))
        .find(|path| is_taken(path))
    {
        return Err(RestoreError::Taken(taken.to_path_buf()));
    }
    for pair in moves {
        done.move_file(Path::new(&pair.from), Path::new(&pair.to))?;
    }
    for (_, displaced) in std::mem::take(&mut done.0).into_iter().take(ours) {
        let _ = std::fs::remove_file(displaced);
    }
    Ok(kept)
}

/// Broken links and folders take a name too.
fn is_taken(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

fn failed(error: io::Error) -> RestoreError {
    RestoreError::Failed(format!("Undo failed: {error}"))
}

/// Moves that are taken back when dropped halfway.
#[derive(Default)]
struct Undoable(Vec<(PathBuf, PathBuf)>);

impl Undoable {
    fn move_file(&mut self, from: &Path, to: &Path) -> Result<(), RestoreError> {
        move_file_preserve(from, to).map_err(|error| match error.kind() {
            ErrorKind::AlreadyExists => RestoreError::Taken(to.to_path_buf()),
            _ => failed(error),
        })?;
        self.0.push((from.to_path_buf(), to.to_path_buf()));
        Ok(())
    }

    fn set_aside(&mut self, path: &Path) -> Result<PathBuf, RestoreError> {
        let place = set_aside(path).map_err(failed)?;
        self.0.push((path.to_path_buf(), place.clone()));
        Ok(place)
    }
}

impl Drop for Undoable {
    fn drop(&mut self) {
        for (from, to) in self.0.iter().rev() {
            if let Err(error) = move_file_preserve(to, from) {
                eprintln!(
                    "[QMO] {} stays at {}: {error}",
                    from.display(),
                    to.display()
                );
            }
        }
    }
}

fn displaced_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map_or_else(|| "media".into(), |name| name.to_string_lossy());
    let stamp = chrono::Local::now().format("%Y%m%d_%H%M%S_%f");
    path.with_file_name(format!(".qmo-undo-{stamp}-{name}"))
}

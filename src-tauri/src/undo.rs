//! Putting files back where they were. Either all of them return or nothing
//! changes, and a file that is now in the way is never replaced.

use crate::fs_util::move_file_preserve;
use crate::models::PathPair;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq, Eq)]
pub enum RestoreError {
    /// Another file has taken this place meanwhile.
    Taken(PathBuf),
    Failed(String),
}

/// Runs `moves`. `generated` are files the app itself wrote in the place of
/// the originals: they make way first, and are only deleted once every
/// original is back.
pub fn restore(moves: &[PathPair], generated: &[PathBuf]) -> Result<(), RestoreError> {
    let mut done = Undoable::default();
    for path in generated.iter().filter(|path| path.exists()) {
        done.move_file(path, &displaced_path(path))?;
    }
    // Before moving any of them, so that the usual case changes nothing. The
    // move itself refuses too, for a file that appears in between.
    if let Some(taken) = moves
        .iter()
        .map(|pair| Path::new(&pair.to))
        .find(|path| path.symlink_metadata().is_ok())
    {
        return Err(RestoreError::Taken(taken.to_path_buf()));
    }
    let set_aside = done.0.len();
    for pair in moves {
        done.move_file(Path::new(&pair.from), Path::new(&pair.to))?;
    }
    for (_, displaced) in std::mem::take(&mut done.0).into_iter().take(set_aside) {
        let _ = std::fs::remove_file(displaced);
    }
    Ok(())
}

/// Moves that are taken back when dropped halfway.
#[derive(Default)]
struct Undoable(Vec<(PathBuf, PathBuf)>);

impl Undoable {
    fn move_file(&mut self, from: &Path, to: &Path) -> Result<(), RestoreError> {
        move_file_preserve(from, to).map_err(|error| match error.kind() {
            ErrorKind::AlreadyExists => RestoreError::Taken(to.to_path_buf()),
            _ => RestoreError::Failed(format!("Undo failed: {error}")),
        })?;
        self.0.push((from.to_path_buf(), to.to_path_buf()));
        Ok(())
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

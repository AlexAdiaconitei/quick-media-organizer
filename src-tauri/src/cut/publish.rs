//! Temporary files of a cut and the moment they get their final names.

use super::container::Container;
use super::{CutDestination, CutError, CutOutput, CutReport, CutRequest, CutWarning, KeepRange};
use crate::fs_util::{apply_timestamps, read_timestamps};
use crate::path_util::{APP_FOLDER_NAME, TRIM_TEMP_PREFIX};
use crate::rename::sanitize_with_feedback;
use crate::video::backup_file_name;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

/// Enough to notice that a file was replaced while it was being read.
#[derive(Debug, Clone, PartialEq)]
pub struct Fingerprint {
    size: u64,
    modified: SystemTime,
}

impl Fingerprint {
    pub fn of(path: &Path) -> io::Result<Self> {
        let metadata = fs::metadata(path)?;
        Ok(Self {
            size: metadata.len(),
            modified: metadata.modified()?,
        })
    }

    pub fn matches(&self, path: &Path) -> bool {
        Self::of(path).is_ok_and(|current| current == *self)
    }
}

/// Hidden files next to the destination, so giving them a name is a rename.
/// Whatever is left when it goes away is deleted.
pub(super) struct Workspace {
    folder: PathBuf,
    id: String,
    files: Vec<PathBuf>,
}

impl Workspace {
    pub fn new(folder: PathBuf) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let id = format!(
            "{}-{}-{}",
            chrono::Local::now().format("%Y%m%d%H%M%S"),
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        Self {
            folder,
            id,
            files: Vec::new(),
        }
    }

    /// Reserves a name; the file does not exist yet.
    pub fn temporary(&mut self, extension: &str) -> PathBuf {
        let name = format!(
            "{TRIM_TEMP_PREFIX}{}-{}.{extension}",
            self.id,
            self.files.len()
        );
        let path = self.folder.join(name);
        self.files.push(path.clone());
        path
    }

    /// A list for ffmpeg's `concat` demuxer. Names are relative to the list
    /// and ours, so there is nothing to escape.
    pub fn list_of(&mut self, segments: &[PathBuf]) -> io::Result<PathBuf> {
        let list = self.temporary("txt");
        let lines: String = segments
            .iter()
            .filter_map(|segment| segment.file_name())
            .map(|name| format!("file '{}'\n", name.to_string_lossy()))
            .collect();
        fs::write(&list, lines)?;
        Ok(list)
    }

    /// Deletes everything written so far. Names are not used again.
    pub fn clear(&mut self) {
        for file in &self.files {
            let _ = fs::remove_file(file);
        }
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        self.clear();
    }
}

/// A finished and verified cut waiting for its name. Dropping it undoes
/// everything.
pub struct PreparedCut {
    source: PathBuf,
    original: Fingerprint,
    destination: CutDestination,
    output: CutOutput,
    container: Container,
    results: Vec<PathBuf>,
    /// Those of each result.
    pieces: Vec<Vec<KeepRange>>,
    backup_dir: PathBuf,
    warnings: Vec<CutWarning>,
    space: Workspace,
}

impl PreparedCut {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        request: &CutRequest,
        original: Fingerprint,
        space: Workspace,
        container: Container,
        results: Vec<PathBuf>,
        pieces: Vec<Vec<KeepRange>>,
        backup_dir: &Path,
        warnings: Vec<CutWarning>,
    ) -> Self {
        Self {
            source: PathBuf::from(&request.source),
            original,
            destination: request.destination.clone(),
            output: request.output,
            container,
            results,
            pieces,
            backup_dir: backup_dir.to_path_buf(),
            warnings,
            space,
        }
    }

    /// A replacement that did not go through ffmpeg.
    #[cfg(test)]
    pub fn replacing(source: &Path, content: &[u8], extension: &str, backup_dir: &Path) -> Self {
        let mut space = Workspace::new(source.parent().unwrap().to_path_buf());
        let result = space.temporary(extension);
        fs::write(&result, content).unwrap();
        Self {
            source: source.to_path_buf(),
            original: Fingerprint::of(source).unwrap(),
            destination: CutDestination::ReplaceOriginal { confirmed: true },
            output: CutOutput::Joined,
            container: if extension == "mkv" {
                Container::Mkv
            } else {
                Container::Mp4
            },
            results: vec![result],
            pieces: vec![vec![KeepRange {
                start_ms: 0,
                end_ms: 5000,
                name: None,
            }]],
            backup_dir: backup_dir.to_path_buf(),
            warnings: Vec::new(),
            space,
        }
    }

    /// Only renames, so it is quick enough to run with the app state locked.
    pub fn publish(self) -> Result<CutReport, CutError> {
        if !self.original.matches(&self.source) {
            return Err(CutError::SourceChanged);
        }
        let timestamps = read_timestamps(&self.source)?;
        let (outputs, backup) = match self.destination {
            CutDestination::ReplaceOriginal { .. } => {
                let (output, backup) = self.replace_original()?;
                (vec![output], Some(backup))
            }
            _ => (self.name_results()?, None),
        };
        for output in &outputs {
            // Best effort: the files are good and already in place.
            let _ = apply_timestamps(output, &timestamps);
        }
        Ok(CutReport {
            outputs,
            backup,
            warnings: self.warnings,
            pieces: self.pieces.into_iter().flatten().collect(),
        })
    }

    fn name_results(&self) -> Result<Vec<PathBuf>, CutError> {
        let mut published: Vec<PathBuf> = Vec::new();
        for (index, result) in self.results.iter().enumerate() {
            let named = reserve_free_name(&self.space.folder, &self.stem(index), self.extension())
                .and_then(|output| move_onto(result, &output).map(|()| output));
            match named {
                Ok(output) => published.push(output),
                Err(error) => {
                    for output in &published {
                        let _ = fs::remove_file(output);
                    }
                    return Err(error.into());
                }
            }
        }
        Ok(published)
    }

    fn stem(&self, index: usize) -> String {
        let chosen = self.pieces[index][0]
            .name
            .as_deref()
            .map(|name| sanitize_with_feedback(name).sanitized)
            .filter(|name| !name.is_empty());
        let source = self.source.file_stem().unwrap_or_default();
        let source = source.to_string_lossy();
        match (self.output, chosen) {
            (CutOutput::Separate, Some(name)) => name,
            (CutOutput::Separate, None) => format!("{source}_{:02}", index + 1),
            (CutOutput::Joined, _) => format!("{source}_cut"),
        }
    }

    fn extension(&self) -> &'static str {
        self.container.extension()
    }

    fn replace_original(&self) -> Result<(PathBuf, PathBuf), CutError> {
        let result = &self.results[0];
        let keeps_name = self
            .source
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case(self.extension()));
        let output = if keeps_name {
            self.source.clone()
        } else {
            let stem = self.source.file_stem().unwrap_or_default();
            reserve_free_name(
                &self.space.folder,
                &stem.to_string_lossy(),
                self.extension(),
            )?
        };
        let give_up = |error: io::Error| {
            if !keeps_name {
                let _ = fs::remove_file(&output);
            }
            CutError::from(error)
        };

        let backup = self.set_original_aside().map_err(give_up)?;
        if let Err(error) = fs::rename(result, &output) {
            // Between both renames the backup is the only original.
            fs::rename(&backup, &self.source).map_err(|undo| {
                CutError::Failed(format!(
                    "Could not replace the video ({error}) nor put it back ({undo}). It is in {}.",
                    backup.display()
                ))
            })?;
            return Err(give_up(error));
        }
        Ok((output, backup))
    }

    /// Renames the original into the backup folder. An album can contain
    /// folders of another volume, where that rename is impossible: then the
    /// backup stays beside the video.
    fn set_original_aside(&self) -> io::Result<PathBuf> {
        let name = backup_file_name(&self.source);
        let beside = self.space.folder.join(APP_FOLDER_NAME).join("trim-backups");
        let into = |folder: &Path| {
            fs::create_dir_all(folder)?;
            let backup = folder.join(&name);
            fs::rename(&self.source, &backup).map(|()| backup)
        };
        into(&self.backup_dir).or_else(|error| {
            if beside == self.backup_dir {
                Err(error)
            } else {
                into(&beside)
            }
        })
    }
}

/// Creates an empty file under the first free name, so nobody else can take it
/// before the result arrives.
fn reserve_free_name(folder: &Path, stem: &str, extension: &str) -> io::Result<PathBuf> {
    for attempt in 1..10_000 {
        let name = if attempt == 1 {
            format!("{stem}.{extension}")
        } else {
            format!("{stem} ({attempt}).{extension}")
        };
        let path = folder.join(name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => return Ok(path),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            // Windows reports a folder with that name this way.
            Err(_) if path.exists() => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        ErrorKind::AlreadyExists,
        format!("There is no free name for {stem}.{extension}."),
    ))
}

/// Moves a result over the empty file that was keeping its name.
fn move_onto(result: &Path, reserved: &Path) -> io::Result<()> {
    fs::rename(result, reserved).inspect_err(|_| {
        let _ = fs::remove_file(reserved);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_taken_name_is_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("match_cut.mp4"), b"mine").unwrap();
        let free = reserve_free_name(dir.path(), "match_cut", "mp4").unwrap();
        assert_eq!(free, dir.path().join("match_cut (2).mp4"));
        assert_eq!(fs::read(dir.path().join("match_cut.mp4")).unwrap(), b"mine");
    }

    #[test]
    fn dropping_a_prepared_cut_leaves_only_the_original() {
        let dir = tempfile::tempdir().unwrap();
        let video = dir.path().join("a.mp4");
        fs::write(&video, b"original").unwrap();
        drop(PreparedCut::replacing(&video, b"cut", "mp4", dir.path()));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_backup_folder_that_cannot_be_used_falls_back_beside_the_video() {
        let dir = tempfile::tempdir().unwrap();
        let video = dir.path().join("a.mp4");
        fs::write(&video, b"original").unwrap();
        let blocked = dir.path().join("blocked");
        fs::write(&blocked, b"a file, not a folder").unwrap();

        let report = PreparedCut::replacing(&video, b"cut", "mp4", &blocked)
            .publish()
            .unwrap();

        assert_eq!(fs::read(&video).unwrap(), b"cut");
        assert_eq!(fs::read(report.backup.unwrap()).unwrap(), b"original");
    }
}

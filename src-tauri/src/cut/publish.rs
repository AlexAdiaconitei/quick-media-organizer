//! Temporary files of a cut and the moment they get their final names.

use super::container::Container;
use super::files::{is_in_use, move_to_free_name, numbered_names, Fingerprint, Publication};
use super::note::TrimNote;
use super::{CutDestination, CutError, CutOutput, CutReport, CutRequest, CutWarning, KeepRange};
use crate::fs_util::{apply_timestamps, read_timestamps, rename_once_free, TimestampSnapshot};
use crate::path_util::{shorten_stem, APP_FOLDER_NAME, TRIM_TEMP_PREFIX};
use crate::rename::sanitize_with_feedback;
use crate::video::backup_file_name;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Room for what may follow the name of the video: `_cut (9999).webm`.
const NAME_ENDING: usize = 20;

/// Hidden files next to the destination, so giving them a name is a rename.
/// Whatever is left when it goes away is deleted.
pub(super) struct Workspace {
    folder: PathBuf,
    id: String,
    files: Vec<PathBuf>,
}

impl Workspace {
    pub fn new(folder: PathBuf, tag: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let id = format!(
            "{tag}{}-{}-{}",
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

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// A list for ffmpeg's `concat` demuxer. Paths are absolute: it takes the
    /// others for web addresses, where `#` and `%` mean something.
    pub fn list_of(&mut self, segments: &[PathBuf]) -> io::Result<PathBuf> {
        let list = self.temporary("txt");
        let mut lines = String::new();
        for segment in segments {
            let path = std::path::absolute(segment)?;
            let path = path.to_string_lossy().replace('\'', r"'\''");
            lines += &format!("file '{path}'\n");
        }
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
        let request = CutRequest {
            source: source.to_string_lossy().into_owned(),
            keep: vec![KeepRange {
                start_ms: 0,
                end_ms: 5000,
                name: None,
            }],
            output: CutOutput::Joined,
            precision: super::CutPrecision::Keyframe,
            destination: CutDestination::ReplaceOriginal { confirmed: true },
        };
        Self::fake(&request, content, extension, backup_dir, "")
    }

    /// Any cut with a single result that did not go through ffmpeg.
    #[cfg(test)]
    pub fn fake(
        request: &CutRequest,
        content: &[u8],
        extension: &str,
        backup_dir: &Path,
        temp_tag: &str,
    ) -> Self {
        let source = Path::new(&request.source);
        let mut space = Workspace::new(source.parent().unwrap().to_path_buf(), temp_tag);
        let result = space.temporary(extension);
        fs::write(&result, content).unwrap();
        let container = if extension == "mkv" {
            Container::Mkv
        } else {
            Container::Mp4
        };
        Self::new(
            request,
            Fingerprint::of(source).unwrap(),
            space,
            container,
            vec![result],
            vec![request.keep.clone()],
            backup_dir,
            Vec::new(),
        )
    }

    /// Leaves the result as it will be when it is published, so that whoever
    /// has to recognise it afterwards can write down how. Of a cut with a
    /// single result.
    pub fn seal(&self) -> Result<Publication, CutError> {
        self.date_results()?;
        let temporary = &self.results[0];
        let wanted = match self.destination {
            CutDestination::ReplaceOriginal { .. } => self.names_in_place().next(),
            _ => numbered_names(self.space.folder(), &self.stem(0), self.extension()).next(),
        };
        Ok(Publication {
            temporary: temporary.clone(),
            wanted: wanted.unwrap_or_default(),
            file: Fingerprint::of(temporary)?,
        })
    }

    fn date_results(&self) -> Result<(), CutError> {
        let dates = Dates::of(&self.source)?;
        for result in &self.results {
            // Best effort: the files are good. Done before they get their
            // names, so that they do not change any more afterwards.
            let _ = dates.apply(result);
        }
        Ok(())
    }

    /// Only renames, so it is quick enough to run with the app state locked.
    pub fn publish(self) -> Result<CutReport, CutError> {
        if !self.original.matches(&self.source) {
            return Err(CutError::SourceChanged);
        }
        self.date_results()?;
        let (outputs, backup, note) = match self.destination {
            CutDestination::ReplaceOriginal { .. } => {
                let replaced = self.replace_original()?;
                (
                    vec![replaced.output],
                    Some(replaced.aside.backup),
                    Some(replaced.aside.note),
                )
            }
            _ => (self.name_results()?, None, None),
        };
        Ok(CutReport {
            outputs,
            backup,
            note,
            warnings: self.warnings,
            pieces: self.pieces.into_iter().flatten().collect(),
        })
    }

    fn name_results(&self) -> Result<Vec<PathBuf>, CutError> {
        let mut published: Vec<PathBuf> = Vec::new();
        for (index, result) in self.results.iter().enumerate() {
            let names = numbered_names(self.space.folder(), &self.stem(index), self.extension());
            match move_to_free_name(result, names) {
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
        let source = shorten_stem(&source, NAME_ENDING);
        match (self.output, chosen) {
            (CutOutput::Separate, Some(name)) => shorten_stem(&name, NAME_ENDING).to_string(),
            (CutOutput::Separate, None) => format!("{source}_{:02}", index + 1),
            (CutOutput::Joined, _) => format!("{source}_cut"),
        }
    }

    fn extension(&self) -> &'static str {
        self.container.extension()
    }

    /// Names for the file that replaces the original: its own, or a free one
    /// if the container is another.
    fn names_in_place(&self) -> Box<dyn Iterator<Item = PathBuf>> {
        let keeps_name = self
            .source
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case(self.extension()));
        if keeps_name {
            return Box::new(std::iter::once(self.source.clone()));
        }
        let stem = self.source.file_stem().unwrap_or_default();
        let stem = stem.to_string_lossy();
        let stem = shorten_stem(&stem, NAME_ENDING);
        let names = numbered_names(self.space.folder(), stem, self.extension());
        Box::new(names.filter(|name| !name.exists()))
    }

    fn replace_original(&self) -> Result<Replaced, CutError> {
        let mut names = self.names_in_place();
        let no_name = || io::Error::new(ErrorKind::AlreadyExists, "There is no free name.");
        let mut output = names.next().ok_or_else(no_name)?;
        let aside = self.set_original_aside(&output)?;
        let placed = loop {
            match rename_once_free(&self.results[0], &output) {
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                    // Taken a moment ago. The note must always say the truth.
                    let Some(next) = names.next() else {
                        break Err(error);
                    };
                    output = next;
                    if let Err(error) = self.write_note(&aside.backup, &output) {
                        break Err(error);
                    }
                }
                other => break other,
            }
        };
        if let Err(error) = placed {
            // Between both renames the backup is the only original. If it
            // cannot return, the note stays to tell where it is.
            rename_once_free(&aside.backup, &self.source).map_err(|undo| {
                CutError::Failed(format!(
                    "Could not replace the video ({error}) nor put it back ({undo}). It is in {}.",
                    aside.backup.display()
                ))
            })?;
            let _ = fs::remove_file(&aside.note);
            return Err(error.into());
        }
        Ok(Replaced { output, aside })
    }

    /// Renames the original into the backup folder. An album can contain
    /// folders of another volume, where that rename is impossible: then the
    /// backup stays beside the video.
    fn set_original_aside(&self, output: &Path) -> Result<Aside, CutError> {
        let name = backup_file_name(&self.source);
        let beside = self
            .space
            .folder()
            .join(APP_FOLDER_NAME)
            .join("trim-backups");
        let into = |folder: &Path| {
            let is_new = !folder.exists();
            fs::create_dir_all(folder)?;
            let backup = folder.join(&name);
            let moved = self.write_note(&backup, output).and_then(|note| {
                rename_once_free(&self.source, &backup).inspect_err(|_| {
                    let _ = fs::remove_file(&note);
                })?;
                Ok(Aside { backup, note })
            });
            if moved.is_err() && is_new {
                // Only succeeds if it is empty.
                let _ = fs::remove_dir(folder);
            }
            moved
        };
        let aside = into(&self.backup_dir).or_else(|error| {
            if beside == self.backup_dir || is_in_use(&error) {
                Err(error)
            } else {
                into(&beside)
            }
        });
        aside.map_err(|error| {
            if is_in_use(&error) {
                CutError::InUse
            } else {
                error.into()
            }
        })
    }

    fn write_note(&self, backup: &Path, output: &Path) -> io::Result<PathBuf> {
        let result = &self.results[0];
        let path = TrimNote::path_for(backup);
        TrimNote::new(
            backup.parent().unwrap_or(Path::new(".")),
            [&self.source, backup, result, output],
            self.original,
            Fingerprint::of(result)?,
        )
        .ok_or_else(|| {
            io::Error::new(
                ErrorKind::CrossesDevices,
                "The backup folder is in another volume.",
            )
        })?
        .write(&path)?;
        Ok(path)
    }
}

/// The original once it is out of the way.
struct Aside {
    backup: PathBuf,
    note: PathBuf,
}

struct Replaced {
    output: PathBuf,
    aside: Aside,
}

/// Those of a file, which its cuts inherit.
struct Dates {
    used: TimestampSnapshot,
    #[cfg(windows)]
    created: std::time::SystemTime,
}

impl Dates {
    fn of(path: &Path) -> io::Result<Self> {
        Ok(Self {
            used: read_timestamps(path)?,
            #[cfg(windows)]
            created: fs::metadata(path)?.created()?,
        })
    }

    fn apply(&self, path: &Path) -> io::Result<()> {
        #[cfg(windows)]
        {
            use std::os::windows::fs::FileTimesExt;
            fs::File::options()
                .write(true)
                .open(path)?
                .set_times(fs::FileTimes::new().set_created(self.created))?;
        }
        apply_timestamps(path, &self.used)
    }
}

#[cfg(test)]
mod tests {
    use super::super::note::TrimStage;
    use super::*;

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
        assert!(report.note.unwrap().exists());
    }

    fn only_note(folder: &Path) -> TrimNote {
        let notes: Vec<PathBuf> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| TrimNote::is_note(path))
            .collect();
        assert_eq!(notes.len(), 1, "{notes:?}");
        TrimNote::read(&notes[0]).unwrap()
    }

    /// Stops where the app could be killed and looks at what a new start
    /// would find.
    #[test]
    fn an_interrupted_replacement_can_be_understood_later() {
        for (name, output) in [("clip.mp4", "clip.mp4"), ("clip.mts", "clip.mp4")] {
            let dir = tempfile::tempdir().unwrap();
            let video = dir.path().join(name);
            let backups = dir.path().join(APP_FOLDER_NAME).join("trim-backups");
            fs::write(&video, b"original").unwrap();
            fs::create_dir_all(&backups).unwrap();
            let prepared = PreparedCut::replacing(&video, b"cut", "mp4", &backups);
            let output = dir.path().join(output);

            prepared
                .write_note(&backups.join("clip_1.mp4"), &output)
                .unwrap();
            let note = only_note(&backups);
            assert_eq!(note.stage_on_disk(&backups), TrimStage::Untouched);
            fs::remove_file(backups.join("clip_1.mp4.trim.json")).unwrap();

            let aside = prepared.set_original_aside(&output).unwrap();
            let note = only_note(&backups);
            assert_eq!(
                note.stage_on_disk(&backups),
                TrimStage::OriginalAside { result_ready: true }
            );
            // No empty file that could be taken for a video.
            let visible = fs::read_dir(dir.path()).unwrap().count();
            assert_eq!(visible, 2, "the app folder and the temporary file");
            assert_eq!(note.original, format!("../../{name}"));

            crate::fs_util::rename_new(&prepared.results[0], &output).unwrap();
            assert_eq!(note.stage_on_disk(&backups), TrimStage::Replaced);
            assert_eq!(fs::read(aside.backup).unwrap(), b"original");
        }
    }
}

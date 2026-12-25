//! The note that a replacement leaves in the backup folder while it lasts.
//!
//! Replacing a video takes two renames. If the app dies in between, the album
//! shows neither the original nor the result; if it dies right after them,
//! nothing knows that the change can be undone. The note is written before the
//! first rename and removed when the undo entry is on disk, so finding one
//! means that a replacement was interrupted.

// Nothing recovers yet: that needs the reading half of this module.
#![allow(dead_code)]

use super::files::Fingerprint;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

const SCHEMA: u32 = 1;
pub(super) const SUFFIX: &str = ".trim.json";

/// Paths are relative to the folder of the note, with `/`, so that it is still
/// valid if the album is moved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrimNote {
    pub schema: u32,
    /// Where the original was.
    pub original: String,
    /// Where it is set aside.
    pub backup: String,
    /// The finished result before it gets its name.
    pub temporary: String,
    /// That name. Often the same as `original`.
    pub output: String,
    pub original_file: Fingerprint,
    pub result_file: Fingerprint,
}

/// How far an interrupted replacement went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrimStage {
    /// The original never moved, or it is back. At most, there is a temporary
    /// file to delete and a second link to the original in the backup folder.
    Untouched,
    /// The original is in the backup folder and its place is empty.
    /// `result_ready` says whether the temporary file can still take it.
    OriginalAside { result_ready: bool },
    /// Both renames were done and only the undo entry may be missing. If the
    /// temporary file is still there, it is a second link to the result.
    Replaced,
    /// Some file is not the one that the note describes. Nothing can be
    /// overwritten or deleted.
    Unclear,
}

impl TrimNote {
    /// `None` when some path cannot be expressed from `folder`.
    pub(super) fn new(
        folder: &Path,
        [original, backup, temporary, output]: [&Path; 4],
        original_file: Fingerprint,
        result_file: Fingerprint,
    ) -> Option<Self> {
        Some(Self {
            schema: SCHEMA,
            original: relative(folder, original)?,
            backup: relative(folder, backup)?,
            temporary: relative(folder, temporary)?,
            output: relative(folder, output)?,
            original_file,
            result_file,
        })
    }

    /// The name of the note that goes with a backup.
    pub(super) fn path_for(backup: &Path) -> PathBuf {
        let mut name = backup.file_name().unwrap_or_default().to_os_string();
        name.push(SUFFIX);
        backup.with_file_name(name)
    }

    pub fn is_note(path: &Path) -> bool {
        path.file_name()
            .is_some_and(|name| name.to_string_lossy().ends_with(SUFFIX))
    }

    /// On disk when it returns, and never half written.
    pub(super) fn write(&self, path: &Path) -> io::Result<()> {
        let draft = path.with_extension("tmp");
        let written = fs::File::create(&draft).and_then(|mut file| {
            file.write_all(&serde_json::to_vec_pretty(self)?)?;
            file.sync_all()
        });
        written
            .and_then(|()| fs::rename(&draft, path))
            .inspect_err(|_| {
                let _ = fs::remove_file(&draft);
            })
    }

    /// Refuses notes of a later version, which may mean something else.
    pub fn read(path: &Path) -> io::Result<Self> {
        let note: Self = serde_json::from_slice(&fs::read(path)?)?;
        if note.schema != SCHEMA {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                format!("Unknown trim note version: {}", note.schema),
            ));
        }
        Ok(note)
    }

    /// Where the replacement stopped. Only looks at the disk through
    /// `file_at`, which describes the file at a path of the note, if any.
    pub fn stage(&self, file_at: impl Fn(&str) -> Option<Fingerprint>) -> TrimStage {
        let original = file_at(&self.original);
        let backup = file_at(&self.backup);
        let temporary = file_at(&self.temporary);
        let output = file_at(&self.output);
        let result_ready = temporary == Some(self.result_file);

        // Where a rename is a link and a removal, stopping in between leaves
        // the same file under both names.
        let is_replaced = output == Some(self.result_file);
        if original == Some(self.original_file)
            && (backup.is_none() || (backup == original && !is_replaced))
        {
            return TrimStage::Untouched;
        }
        if backup != Some(self.original_file) {
            return TrimStage::Unclear;
        }
        if is_replaced && (temporary.is_none() || result_ready) {
            return TrimStage::Replaced;
        }
        if original.is_none() && (temporary.is_none() || result_ready) {
            return TrimStage::OriginalAside { result_ready };
        }
        TrimStage::Unclear
    }

    /// One of the paths of a note that is in `folder`.
    pub fn path_of(&self, folder: &Path, path: &str) -> PathBuf {
        let mut full = std::path::absolute(folder).unwrap_or_else(|_| folder.to_path_buf());
        for part in path.split('/') {
            match part {
                ".." => {
                    full.pop();
                }
                name => full.push(name),
            }
        }
        full
    }

    /// [`stage`](Self::stage) of a note that is in `folder`.
    pub fn stage_on_disk(&self, folder: &Path) -> TrimStage {
        self.stage(|path| Fingerprint::of(&folder.join(path)).ok())
    }
}

fn relative(folder: &Path, path: &Path) -> Option<String> {
    let (folder, path) = (
        std::path::absolute(folder).ok()?,
        std::path::absolute(path).ok()?,
    );
    let shared = folder
        .components()
        .zip(path.components())
        .take_while(|(one, other)| one == other)
        .count();
    if shared == 0 {
        return None;
    }
    let up = folder.components().skip(shared).map(|_| "..".to_string());
    let down = path.components().skip(shared).map(|part| match part {
        Component::Normal(name) => name.to_str().map(str::to_string),
        // Another drive.
        _ => None,
    });
    let parts: Option<Vec<String>> = up.map(Some).chain(down).collect();
    Some(parts?.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGINAL: Fingerprint = Fingerprint {
        size: 10,
        modified_ns: 1,
    };
    const RESULT: Fingerprint = Fingerprint {
        size: 5,
        modified_ns: 1,
    };
    const OTHER: Fingerprint = Fingerprint {
        size: 7,
        modified_ns: 2,
    };

    fn note(output: &str) -> TrimNote {
        TrimNote {
            schema: SCHEMA,
            original: "../../clip.mts".into(),
            backup: "clip_1.mts".into(),
            temporary: "../../.trim-tmp-1.mp4".into(),
            output: output.into(),
            original_file: ORIGINAL,
            result_file: RESULT,
        }
    }

    #[test]
    fn every_moment_of_a_replacement_is_recognised() {
        let aside = |result_ready| TrimStage::OriginalAside { result_ready };
        // original, backup, temporary, output
        let cases = [
            (
                [Some(ORIGINAL), None, Some(RESULT), None],
                TrimStage::Untouched,
            ),
            ([Some(ORIGINAL), None, None, None], TrimStage::Untouched),
            // The name of the result was taken by someone else.
            (
                [Some(ORIGINAL), None, Some(RESULT), Some(OTHER)],
                TrimStage::Untouched,
            ),
            ([None, Some(ORIGINAL), Some(RESULT), None], aside(true)),
            ([None, Some(ORIGINAL), None, None], aside(false)),
            (
                [None, Some(ORIGINAL), None, Some(RESULT)],
                TrimStage::Replaced,
            ),
            (
                [Some(OTHER), Some(ORIGINAL), Some(RESULT), None],
                TrimStage::Unclear,
            ),
            (
                [None, Some(ORIGINAL), Some(OTHER), None],
                TrimStage::Unclear,
            ),
            ([None, Some(OTHER), None, Some(RESULT)], TrimStage::Unclear),
            // Without a rename that refuses to replace, the file is linked to
            // its new name and then removed from the old one.
            (
                [Some(ORIGINAL), Some(ORIGINAL), Some(RESULT), None],
                TrimStage::Untouched,
            ),
            (
                [None, Some(ORIGINAL), Some(RESULT), Some(RESULT)],
                TrimStage::Replaced,
            ),
            (
                [Some(ORIGINAL), Some(OTHER), Some(RESULT), None],
                TrimStage::Unclear,
            ),
            (
                [None, Some(ORIGINAL), Some(OTHER), Some(RESULT)],
                TrimStage::Unclear,
            ),
            (
                [None, Some(ORIGINAL), Some(RESULT), Some(OTHER)],
                aside(true),
            ),
            ([Some(OTHER), None, None, None], TrimStage::Unclear),
            ([None, None, None, None], TrimStage::Unclear),
        ];
        let note = note("../../clip.mp4");
        let paths = [&note.original, &note.backup, &note.temporary, &note.output];
        for (files, expected) in cases {
            let stage = note.stage(|path| {
                let index = paths.iter().position(|known| *known == path).unwrap();
                files[index]
            });
            assert_eq!(stage, expected, "{files:?}");
        }
    }

    #[test]
    fn a_result_with_the_name_of_the_original_is_not_taken_for_it() {
        let note = note("../../clip.mts");
        let replaced = note.stage(|path| match path {
            "../../clip.mts" => Some(RESULT),
            "clip_1.mts" => Some(ORIGINAL),
            _ => None,
        });
        assert_eq!(replaced, TrimStage::Replaced);
        let linked = note.stage(|path| match path {
            "clip_1.mts" => Some(ORIGINAL),
            _ => Some(RESULT),
        });
        assert_eq!(linked, TrimStage::Replaced);
        let taken = note.stage(|path| match path {
            "../../clip.mts" => Some(OTHER),
            "clip_1.mts" => Some(ORIGINAL),
            _ => Some(RESULT),
        });
        assert_eq!(taken, TrimStage::Unclear);
    }

    #[test]
    fn a_note_of_a_later_version_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.mp4.trim.json");
        let mut note = note("../../clip.mp4");
        note.write(&path).unwrap();
        assert_eq!(TrimNote::read(&path).unwrap(), note);
        note.schema = SCHEMA + 1;
        note.write(&path).unwrap();
        assert!(TrimNote::read(&path).is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}

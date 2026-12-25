//! `workspaces/<id>/edits/<hash>.json`: cuts of a video that have not been
//! exported yet. Those of a video outside every workspace are in
//! `<data>/edits/`.
//!
//! A file is named after the path of its video, relative to the album, so that
//! an album can move. It also says which version of the video the cuts were
//! made on: that finds them again when the video is renamed, and tells when
//! the video is no longer the one that was cut.

use super::json::{self, Parsed, SCHEMA_VERSION};
use super::paths::{is_windows_path, to_absolute, to_relative};
use super::{Storage, NEWER_VERSION};
use crate::cut::{Fingerprint, KeepRange};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

const EDITS_DIR: &str = "edits";

/// What the user was doing with the video.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum EditMode {
    /// Removing parts of it.
    #[default]
    Parts,
    /// Taking clips out of it.
    Clips,
}

/// What the editor needs to go on where it was. The work of both modes is
/// here, whichever is being used.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VideoEdit {
    /// What stays, in order. Two parts may touch.
    pub keep: Vec<KeepRange>,
    #[serde(default)]
    pub playhead_ms: u64,
    /// The user chose to re-encode.
    #[serde(default)]
    pub exact: bool,
    /// They are being exported, or were, over the video itself.
    #[serde(default)]
    pub exported: bool,
    #[serde(default)]
    pub mode: EditMode,
    /// In the order of the user. They may overlap. Without a name of its own,
    /// one gets it from `clip_names`.
    #[serde(default)]
    pub clips: Vec<KeepRange>,
    /// Template for the names of the clips, if it is not the usual one.
    #[serde(default)]
    pub clip_names: Option<String>,
}

/// Answer to opening a video in the editor.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OpenedEdit {
    /// Of the video as it is now. Has to come back with every save.
    pub version: String,
    pub edit: Option<VideoEdit>,
    /// The cuts were made on another version of the video. If they are
    /// `exported` too, they are already made in this one, and only the clips
    /// count.
    pub changed: bool,
}

#[derive(Serialize, Deserialize)]
struct StoredEdit {
    schema_version: u32,
    /// Relative to the album, or absolute outside of any.
    source: String,
    version: String,
    #[serde(flatten)]
    edit: VideoEdit,
}

/// A folder of edits, and the album that their paths are relative to.
struct Drawer {
    dir: PathBuf,
    album: Option<PathBuf>,
}

impl Drawer {
    fn source(&self, video: &str) -> String {
        self.album
            .as_ref()
            .and_then(|album| to_relative(&album.to_string_lossy(), video))
            .unwrap_or_else(|| video.to_string())
    }

    fn file(&self, video: &str) -> PathBuf {
        let mut source = self.source(video);
        if is_windows_path(video) {
            // Two spellings of a path are the same file.
            source = source.replace('\\', "/").to_lowercase();
        }
        self.dir.join(format!("{:016x}.json", stable_hash(&source)))
    }

    fn video_of(&self, stored: &StoredEdit) -> PathBuf {
        match &self.album {
            Some(album) => to_absolute(album, &stored.source).into(),
            None => PathBuf::from(&stored.source),
        }
    }
}

/// FNV-1a. The one of the standard library may change with the compiler, and
/// these names have to last.
fn stable_hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Tells two versions of a file apart. Text, because the window cannot hold
/// the date as a number without rounding it.
fn version_of(video: &Path) -> Result<String, String> {
    let file = Fingerprint::of(video).map_err(|error| match error.kind() {
        ErrorKind::NotFound => "editor.videoMissing".to_string(),
        _ => error.to_string(),
    })?;
    Ok(format!("{}-{}", file.size, file.modified_ns))
}

fn name_of(file: &Path) -> String {
    let name = file.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

impl Storage {
    pub fn open_edit(&self, video: &Path) -> Result<OpenedEdit, String> {
        let version = version_of(video)?;
        let path = video.to_string_lossy();
        let mut older = None;
        let drawers = self.drawers(&path);
        for drawer in &drawers {
            match self.read_edit(&drawer.file(&path))? {
                Some(stored) if stored.version == version => {
                    return Ok(OpenedEdit {
                        version,
                        edit: Some(stored.edit),
                        changed: false,
                    });
                }
                Some(stored) => older = older.or(Some(stored.edit)),
                None => {}
            }
        }
        let renamed = drawers
            .iter()
            .find_map(|drawer| self.edit_of_renamed(drawer, video, &version));
        // Exported cuts are of no use for what replaced the video, but clips
        // that were not exported may be: the user has to look at them.
        let is_useful = |edit: &VideoEdit| !edit.exported || !edit.clips.is_empty();
        let older = older.filter(|edit| renamed.is_none() && is_useful(edit));
        Ok(OpenedEdit {
            version,
            changed: older.is_some(),
            edit: renamed.or(older),
        })
    }

    /// After the app moved these videos, all at once. Best effort: where the
    /// cuts are now, [`Self::open_edit`] still finds them by their version.
    pub fn move_edits(&self, moves: &[(PathBuf, PathBuf)]) {
        let mut arriving = Vec::new();
        let mut left = Vec::new();
        for (from, to) in moves {
            let (old, new) = (from.to_string_lossy(), to.to_string_lossy());
            let Ok(version) = version_of(to) else {
                continue;
            };
            for drawer in self.drawers(&old) {
                let file = drawer.file(&old);
                let stored = self.read_edit(&file).ok().flatten();
                let Some(mut stored) = stored.filter(|stored| stored.version == version) else {
                    continue;
                };
                stored.source = drawer.source(&new);
                // Under a name of its own until every one has been read: two
                // videos may have exchanged theirs.
                let waiting = drawer.dir.join(format!("moved-{}", name_of(&file)));
                if json::write_versioned(&waiting, &stored).is_ok() {
                    arriving.push((waiting, drawer.file(&new)));
                    left.push(file);
                }
            }
        }
        for file in left {
            let _ = fs::remove_file(file);
        }
        for (waiting, file) in arriving {
            let _ = fs::rename(waiting, file);
        }
    }

    /// `None` forgets the cuts. `version` is the one that opening it gave.
    pub fn save_edit(
        &self,
        video: &Path,
        version: &str,
        edit: Option<&VideoEdit>,
    ) -> Result<(), String> {
        let path = video.to_string_lossy();
        let drawers = self.drawers(&path);
        let (first, others) = drawers.split_first().ok_or("There is nowhere to save.")?;
        if let Some(edit) = edit {
            json::write_versioned(
                &first.file(&path),
                &StoredEdit {
                    schema_version: SCHEMA_VERSION,
                    source: first.source(&path),
                    version: version.to_string(),
                    edit: edit.clone(),
                },
            )?;
            // The one from before it was renamed would pass for newer.
            for file in self.left_behind(first, video, version) {
                let _ = fs::remove_file(file);
            }
        } else {
            self.forget_edit(first, &path, version)?;
        }
        // From before its album was on the list.
        for drawer in others {
            self.forget_edit(drawer, &path, version)?;
        }
        Ok(())
    }

    fn forget_edit(&self, drawer: &Drawer, video: &str, version: &str) -> Result<(), String> {
        let renamed = self.left_behind(drawer, Path::new(video), version);
        for file in renamed.into_iter().chain([drawer.file(video)]) {
            match fs::remove_file(&file) {
                Err(error) if error.kind() != ErrorKind::NotFound => return Err(error.to_string()),
                _ => {}
            }
        }
        Ok(())
    }

    /// Where the cuts of a video are saved, and then where else they can be.
    fn drawers(&self, video: &str) -> Vec<Drawer> {
        // Without the list, the cuts can still be saved.
        let workspaces = self.workspaces().unwrap_or_default();
        let album = workspaces
            .iter()
            .filter(|workspace| to_relative(&workspace.path, video).is_some())
            .max_by_key(|workspace| workspace.path.len());
        let of_album = album.map(|workspace| Drawer {
            dir: self.workspace_dir(&workspace.id).join(EDITS_DIR),
            album: Some(PathBuf::from(&workspace.path)),
        });
        let loose = Drawer {
            dir: self.data_dir.join(EDITS_DIR),
            album: None,
        };
        of_album.into_iter().chain([loose]).collect()
    }

    fn read_edit(&self, file: &Path) -> Result<Option<StoredEdit>, String> {
        let Some(bytes) = json::read_bytes(file)? else {
            return Ok(None);
        };
        match json::parse::<StoredEdit>(&bytes) {
            Parsed::Ready(stored) => Ok(Some(stored)),
            Parsed::Newer => Err(NEWER_VERSION.into()),
            Parsed::Corrupt => {
                json::set_aside(file)?;
                self.notices.add("storage.editCorrupt", &[]);
                Ok(None)
            }
        }
    }

    /// The same content under a path where that video is no longer.
    fn edit_of_renamed(&self, drawer: &Drawer, video: &Path, version: &str) -> Option<VideoEdit> {
        let is_free = |stored: &StoredEdit| {
            let place = drawer.video_of(stored);
            place == video || version_of(&place).as_deref() != Ok(version)
        };
        self.edits_in(drawer)
            .find(|(_, stored)| stored.version == version && is_free(stored))
            .map(|(_, stored)| stored.edit)
    }

    /// Files with cuts of this version that are not in the place of `video`,
    /// nor of another copy of it.
    fn left_behind(&self, drawer: &Drawer, video: &Path, version: &str) -> Vec<PathBuf> {
        let own = drawer.file(&video.to_string_lossy());
        self.edits_in(drawer)
            .filter(|(file, stored)| {
                let place = drawer.video_of(stored);
                stored.version == version
                    && *file != own
                    && (place == video || version_of(&place).as_deref() != Ok(version))
            })
            .map(|(file, _)| file)
            .collect()
    }

    fn edits_in(&self, drawer: &Drawer) -> impl Iterator<Item = (PathBuf, StoredEdit)> {
        fs::read_dir(&drawer.dir)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "json")
            })
            .filter_map(|path| match json::parse(&fs::read(&path).ok()?) {
                Parsed::Ready(stored) => Some((path, stored)),
                _ => None,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Folder;

    struct Bench {
        dir: tempfile::TempDir,
        storage: Storage,
    }

    impl Bench {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            fs::create_dir(dir.path().join("album")).unwrap();
            let storage = Storage::new(dir.path().join("data"));
            Self { dir, storage }
        }

        fn video(&self, path: &str, content: &str) -> PathBuf {
            let video = self.dir.path().join(path);
            fs::write(&video, content).unwrap();
            video
        }

        fn register(&self, album: &str) -> crate::storage::Workspace {
            let folder = Folder::probe(&self.dir.path().join(album)).unwrap();
            self.storage.add_workspace(&folder).unwrap()
        }

        fn save(&self, video: &Path, edit: &VideoEdit) {
            let version = self.storage.open_edit(video).unwrap().version;
            self.storage.save_edit(video, &version, Some(edit)).unwrap();
        }

        /// The cuts, and whether they are of another version of the video.
        fn open(&self, video: &Path) -> (Option<VideoEdit>, bool) {
            let opened = self.storage.open_edit(video).unwrap();
            (opened.edit, opened.changed)
        }
    }

    fn cuts(start_ms: u64) -> VideoEdit {
        VideoEdit {
            keep: vec![KeepRange {
                start_ms,
                end_ms: 60_000,
                name: None,
            }],
            playhead_ms: 12_000,
            exact: true,
            exported: false,
            mode: EditMode::Parts,
            clips: Vec::new(),
            clip_names: None,
        }
    }

    fn clip(start_ms: u64, end_ms: u64, name: Option<&str>) -> KeepRange {
        KeepRange {
            start_ms,
            end_ms,
            name: name.map(str::to_string),
        }
    }

    /// Out of order, overlapping and beside the cuts of the other mode.
    #[test]
    fn clips_come_back_as_they_were_next_to_the_cuts() {
        let bench = Bench::new();
        let video = bench.video("album/match.mp4", "match");
        let edit = VideoEdit {
            mode: EditMode::Clips,
            clips: vec![clip(30_000, 40_000, Some("goal")), clip(5000, 35_000, None)],
            clip_names: Some("{n} {video}".into()),
            ..cuts(1000)
        };
        bench.save(&video, &edit);
        assert_eq!(bench.open(&video), (Some(edit), false));
    }

    #[test]
    fn cuts_from_before_there_were_clips_are_still_read() {
        let bench = Bench::new();
        let video = bench.video("album/match.mp4", "match");
        bench.save(&video, &cuts(1000));
        let folder = bench.dir.path().join("data/edits");
        let file = fs::read_dir(&folder).unwrap().next().unwrap().unwrap();
        let text = fs::read(file.path()).unwrap();
        let mut old: serde_json::Value = serde_json::from_slice(&text).unwrap();
        for new in ["mode", "clips", "clip_names"] {
            assert!(old.as_object_mut().unwrap().remove(new).is_some());
        }
        fs::write(file.path(), old.to_string()).unwrap();
        assert_eq!(bench.open(&video), (Some(cuts(1000)), false));
    }

    /// The cuts are used up. The clips were never exported.
    #[test]
    fn clips_survive_replacing_the_video_with_its_cuts() {
        let bench = Bench::new();
        let video = bench.video("album/match.mp4", "match");
        let edit = VideoEdit {
            exported: true,
            clips: vec![clip(30_000, 40_000, None)],
            ..cuts(1000)
        };
        bench.save(&video, &edit);
        fs::write(&video, "shorter").unwrap();
        assert_eq!(bench.open(&video), (Some(edit), true));
    }

    #[test]
    fn cuts_come_back_after_a_restart() {
        let bench = Bench::new();
        let video = bench.video("album/match.mp4", "match");
        assert_eq!(bench.open(&video), (None, false));
        bench.save(&video, &cuts(1000));

        let restarted = Storage::new(bench.dir.path().join("data"));
        let opened = restarted.open_edit(&video).unwrap();
        assert_eq!((opened.edit, opened.changed), (Some(cuts(1000)), false));
        // Nothing inside the album.
        assert_eq!(fs::read_dir(video.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn a_video_of_a_workspace_keeps_its_cuts_there() {
        let bench = Bench::new();
        let video = bench.video("album/match.mp4", "match");
        bench.save(&video, &cuts(1000));
        // Opened from Home before the folder was on the list.
        let workspace = bench.register("album");
        assert_eq!(bench.open(&video).0, Some(cuts(1000)));

        bench.save(&video, &cuts(2000));
        let data = bench.dir.path().join("data");
        let edits = data.join("workspaces").join(workspace.id.as_str());
        assert_eq!(fs::read_dir(edits.join("edits")).unwrap().count(), 1);
        assert_eq!(fs::read_dir(data.join("edits")).unwrap().count(), 0);
        assert_eq!(bench.open(&video).0, Some(cuts(2000)));
    }

    #[test]
    fn cuts_survive_moving_the_album() {
        let bench = Bench::new();
        bench.video("album/match.mp4", "match");
        let workspace = bench.register("album");
        bench.save(&bench.dir.path().join("album/match.mp4"), &cuts(1000));

        let (old, new) = (
            bench.dir.path().join("album"),
            bench.dir.path().join("2024"),
        );
        fs::rename(old, &new).unwrap();
        let folder = Folder::probe(&new).unwrap();
        let moved = |workspace: &mut crate::storage::Workspace| workspace.move_to(&folder);
        bench
            .storage
            .change_workspace(&workspace.id, moved)
            .unwrap();
        assert_eq!(
            bench.open(&new.join("match.mp4")),
            (Some(cuts(1000)), false)
        );
    }

    #[test]
    fn cuts_follow_a_renamed_video() {
        let bench = Bench::new();
        let video = bench.video("album/match.mp4", "match");
        bench.register("album");
        bench.save(&video, &cuts(1000));
        // A copy is another video as long as the first one is there.
        let copy = bench.dir.path().join("album/copy.mp4");
        fs::copy(&video, &copy).unwrap();
        let date = fs::metadata(&video).unwrap().modified().unwrap();
        let file = fs::File::options().write(true).open(&copy).unwrap();
        file.set_modified(date).unwrap();
        drop(file);
        assert_eq!(bench.open(&copy), (None, false));

        let renamed = bench.dir.path().join("album/final.mp4");
        fs::rename(&video, &renamed).unwrap();
        assert_eq!(bench.open(&renamed), (Some(cuts(1000)), false));

        // Starting over forgets them for good, whatever their old name.
        let version = bench.storage.open_edit(&renamed).unwrap().version;
        bench.storage.save_edit(&renamed, &version, None).unwrap();
        assert_eq!(bench.open(&renamed), (None, false));
    }

    #[test]
    fn a_video_that_changed_says_so() {
        let bench = Bench::new();
        let video = bench.video("album/match.mp4", "match");
        bench.save(&video, &cuts(1000));
        fs::write(&video, "another match").unwrap();
        assert_eq!(bench.open(&video), (Some(cuts(1000)), true));
    }

    /// Replacing the original leaves a video that is already cut.
    #[test]
    fn exported_cuts_do_not_apply_to_what_replaced_the_video() {
        let bench = Bench::new();
        let video = bench.video("album/match.mp4", "match");
        let exported = VideoEdit {
            exported: true,
            ..cuts(1000)
        };
        bench.save(&video, &exported);
        let original = bench.dir.path().join("original");
        fs::rename(&video, &original).unwrap();
        fs::write(&video, "cut").unwrap();
        assert_eq!(bench.open(&video), (None, false));

        // Undone: the video is back, and so are its cuts.
        fs::rename(&original, &video).unwrap();
        assert_eq!(bench.open(&video), (Some(exported), false));
    }

    #[test]
    fn cuts_that_cannot_be_read_are_kept_aside() {
        let bench = Bench::new();
        let video = bench.video("album/match.mp4", "match");
        bench.save(&video, &cuts(1000));
        let folder = bench.dir.path().join("data/edits");
        let file = fs::read_dir(&folder).unwrap().next().unwrap().unwrap();
        fs::write(file.path(), "{ half").unwrap();

        assert_eq!(bench.open(&video), (None, false));
        assert_eq!(bench.storage.notices.take()[0].key, "storage.editCorrupt");
        bench.save(&video, &cuts(2000));
        assert_eq!(bench.open(&video).0, Some(cuts(2000)));
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
    }
}

//! The names that the files of a block will have, known before moving any.
//!
//! What belongs together keeps the same name before the extension: the two
//! files of a Live Photo, and the ones that other programs leave beside a
//! photo.

use super::key;
use crate::cut::valid_stem;
use crate::media::{is_media_extension, is_video_extension};
use crate::models::{MediaItem, PathPair};
use crate::path_util::shorten_stem;
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// Edits, subtitles and previews: `a.xmp` or `a.jpg.xmp` beside `a.jpg`.
const SIDECARS: [&str; 5] = ["xmp", "aae", "thm", "lrv", "srt"];
/// Room for `_99999` after the name.
const COUNTER_ROOM: usize = 6;

#[derive(Debug, Clone, Copy)]
pub enum Naming<'a> {
    /// All of them go to this folder with the name they have, or a numbered
    /// one if it is taken.
    KeepIn(&'a Path),
    /// Each one stays in its folder: `trip_001`, `trip_002`...
    Count { base: &'a str, start: u32 },
}

/// The files of one item.
#[derive(Debug, Clone)]
pub struct Group {
    /// The one that is shown goes first and the sidecars last.
    pub moves: Vec<PathPair>,
    /// How many of them are in the queue.
    pub media: usize,
    /// It could not keep the name it had, or not have the next number.
    pub is_renamed: bool,
}

/// The names of `items`, in the same order. Those that already have theirs
/// have no moves.
pub fn choose(items: &[&MediaItem], naming: Naming) -> Result<Vec<Group>, String> {
    let sources: HashSet<String> = items
        .iter()
        .flat_map(|item| item.paths.iter().map(|path| key(Path::new(path))))
        .collect();
    let mut found = Folders::default();
    let mut sets = Vec::with_capacity(items.len());
    for item in items {
        let is_there = match naming {
            Naming::KeepIn(folder) => Path::new(&item.paths[0])
                .parent()
                .is_some_and(|parent| key(parent) == key(folder)),
            Naming::Count { .. } => false,
        };
        sets.push(if is_there {
            None
        } else {
            Some(FileSet::new(item, &sources, &mut found)?)
        });
    }

    let leaving: HashSet<String> = sets
        .iter()
        .flatten()
        .flat_map(|set| set.files.iter().map(|(path, _)| key(path)))
        .collect();
    let mut places: HashMap<String, Taken> = HashMap::new();
    let mut number = match naming {
        Naming::Count { start, .. } => start,
        Naming::KeepIn(_) => 0,
    };
    let mut groups = Vec::with_capacity(sets.len());
    for set in &sets {
        let Some(set) = set else {
            groups.push(Group {
                moves: Vec::new(),
                media: 0,
                is_renamed: false,
            });
            continue;
        };
        let folder = match naming {
            Naming::KeepIn(folder) => folder,
            Naming::Count { .. } => &set.folder,
        };
        let taken = match places.entry(key(folder)) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::hash_map::Entry::Vacant(entry) => {
                entry.insert(Taken::read(folder, &leaving)?)
            }
        };
        let (stem, is_renamed) = match naming {
            Naming::KeepIn(_) => first_free_name(set, taken),
            Naming::Count { base, .. } => {
                let base = valid_stem(base);
                if base.is_empty() {
                    return Err("writeName".into());
                }
                let expected = number;
                loop {
                    let stem = format!("{base}_{number:03}");
                    number = number.checked_add(1).ok_or("writeName")?;
                    if !taken.has_stem(&stem) && taken.has_room(set, &stem, true) {
                        break (stem, number - 1 != expected);
                    }
                }
            }
        };
        let is_counted = matches!(naming, Naming::Count { .. });
        let names = set.names(&stem, is_counted);
        taken.add(set, &stem, &names);
        let moves = set
            .files
            .iter()
            .zip(&names)
            .map(|((from, _), name)| PathPair {
                from: from.to_string_lossy().into_owned(),
                to: folder.join(name).to_string_lossy().into_owned(),
            })
            .collect();
        groups.push(Group {
            moves,
            media: set.media,
            is_renamed,
        });
    }
    for group in &mut groups {
        group.moves.retain(|pair| pair.from != pair.to);
    }
    Ok(groups)
}

fn first_free_name(set: &FileSet, taken: &Taken) -> (String, bool) {
    if taken.has_room(set, &set.stem, false) {
        return (set.stem.clone(), false);
    }
    let longest = set.files.iter().map(|(_, ending)| ending.len()).max();
    let short = shorten_stem(&set.stem, longest.unwrap_or_default() + COUNTER_ROOM);
    let mut names = (1u32..).map(|number| format!("{short}_{number:03}"));
    let free = names.find(|stem| taken.has_room(set, stem, false));
    (free.unwrap_or_else(|| set.stem.clone()), true)
}

/// The files of an item, each with what goes after the name they share.
struct FileSet {
    folder: PathBuf,
    stem: String,
    files: Vec<(PathBuf, String)>,
    media: usize,
}

impl FileSet {
    fn new(
        item: &MediaItem,
        sources: &HashSet<String>,
        found: &mut Folders,
    ) -> Result<Self, String> {
        let first = Path::new(&item.paths[0]);
        let folder = first.parent().ok_or("There is no folder.")?.to_path_buf();
        let stem = text(first.file_stem());
        let mut files: Vec<(PathBuf, String)> = item
            .paths
            .iter()
            .map(|path| (PathBuf::from(path), ending(Path::new(path))))
            .collect();
        let media = files.len();
        let beside = found.with_stem(&folder, &stem)?;
        // `a.xmp` can be of a raw file, or of another photo, that stays.
        let is_shared = beside
            .iter()
            .any(|path| !is_sidecar(path) && !sources.contains(&key(path)));
        if !is_shared {
            for path in beside.iter().filter(|path| is_sidecar(path)) {
                files.push((path.clone(), ending(path)));
            }
        }
        for index in 0..media {
            let (path, media_ending) = &files[index];
            let media_ending = media_ending.clone();
            for path in found.with_stem(&folder, &text(path.file_name()))? {
                if is_sidecar(&path) {
                    let ending = format!("{media_ending}{}", ending(&path));
                    files.push((path, ending));
                }
            }
        }
        // Two items of the block with the same name: the first one takes it.
        let mut sidecars = files.split_off(media);
        sidecars.retain(|(path, _)| found.used.insert(key(path)));
        files.extend(sidecars);
        Ok(Self {
            folder,
            stem,
            files,
            media,
        })
    }

    fn names(&self, stem: &str, in_lower_case: bool) -> Vec<String> {
        self.files
            .iter()
            .map(|(_, ending)| {
                if in_lower_case {
                    format!("{stem}{}", ending.to_lowercase())
                } else {
                    format!("{stem}{ending}")
                }
            })
            .collect()
    }

    fn media_files(&self) -> impl Iterator<Item = &Path> {
        let media = self.files.iter().take(self.media);
        media.map(|(path, _)| path.as_path())
    }

    fn source(&self) -> String {
        key(&self.folder.join(&self.stem))
    }
}

/// What there is in the folders that files leave.
#[derive(Default)]
struct Folders {
    /// By folder, the files with each name before the last extension.
    files: HashMap<PathBuf, HashMap<String, Vec<PathBuf>>>,
    /// Sidecars that some item of the block already has.
    used: HashSet<String>,
}

impl Folders {
    fn with_stem(&mut self, folder: &Path, stem: &str) -> Result<Vec<PathBuf>, String> {
        if !self.files.contains_key(folder) {
            let mut by_stem: HashMap<String, Vec<PathBuf>> = HashMap::new();
            for path in list(folder)? {
                let stem = key(Path::new(&text(path.file_stem())));
                by_stem.entry(stem).or_default().push(path);
            }
            self.files.insert(folder.to_path_buf(), by_stem);
        }
        let files = &self.files[folder];
        let mut found = files
            .get(&key(Path::new(stem)))
            .cloned()
            .unwrap_or_default();
        found.sort();
        Ok(found)
    }
}

/// The names that are not free in a folder.
#[derive(Default)]
struct Taken {
    names: HashSet<String>,
    /// By name before the extension, whether each photo or video that has it
    /// is a video, and where it comes from if it is of the block.
    media: HashMap<String, Vec<(bool, Option<String>)>>,
    stems: HashSet<String>,
}

impl Taken {
    /// Without the files that are `leaving`.
    fn read(folder: &Path, leaving: &HashSet<String>) -> Result<Self, String> {
        let mut taken = Self::default();
        for path in list(folder)? {
            if !leaving.contains(&key(&path)) {
                taken.add_file(&path, None);
            }
        }
        Ok(taken)
    }

    fn add_file(&mut self, path: &Path, source: Option<String>) {
        self.names.insert(key(Path::new(&text(path.file_name()))));
        let stem = key(Path::new(&text(path.file_stem())));
        let extension = text(path.extension());
        if is_media_extension(&extension) {
            let files = self.media.entry(stem.clone()).or_default();
            files.push((is_video_extension(&extension), source));
        }
        self.stems.insert(stem);
    }

    fn add(&mut self, set: &FileSet, stem: &str, names: &[String]) {
        for name in names {
            self.add_file(Path::new(name), Some(set.source()));
        }
        self.stems.insert(key(Path::new(stem)));
    }

    fn has_stem(&self, stem: &str) -> bool {
        self.stems.contains(&key(Path::new(stem)))
    }

    /// Whether the names are free and do not make a Live Photo out of a photo
    /// and a video that have nothing to do with each other.
    fn has_room(&self, set: &FileSet, stem: &str, in_lower_case: bool) -> bool {
        let names = set.names(stem, in_lower_case);
        let is_free = |name: &String| !self.names.contains(&key(Path::new(name)));
        if !names.iter().all(is_free) {
            return false;
        }
        let source = set.source();
        let Some(others) = self.media.get(&key(Path::new(stem))) else {
            return true;
        };
        others
            .iter()
            .filter(|(_, from)| from.as_ref() != Some(&source))
            .all(|(is_video, _)| {
                set.media_files()
                    .all(|file| is_video_extension(&text(file.extension())) == *is_video)
            })
    }
}

fn list(folder: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        // It will be created.
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("{}: {error}", folder.display())),
    };
    entries
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<_, _>>()
        .map_err(|error| format!("{}: {error}", folder.display()))
}

fn is_sidecar(path: &Path) -> bool {
    let extension = text(path.extension()).to_ascii_lowercase();
    SIDECARS.contains(&extension.as_str())
}

/// `.jpg`, or nothing.
fn ending(path: &Path) -> String {
    match path.extension() {
        Some(extension) => format!(".{}", extension.to_string_lossy()),
        None => String::new(),
    }
}

fn text(part: Option<&OsStr>) -> String {
    part.unwrap_or_default().to_string_lossy().into_owned()
}

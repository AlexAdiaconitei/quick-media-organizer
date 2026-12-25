use crate::models::{MediaItem, MediaKind, SortMode};
use crate::path_util::{APP_FOLDER_NAME, IGNORED_FOLDER_NAMES, OWN_FILE_PREFIXES};
use chrono::{DateTime, Utc};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use walkdir::WalkDir;

pub const IMAGE_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "png", "webp", "gif", "heic", "heif", "bmp", "tiff", "tif",
];
pub const VIDEO_EXTENSIONS: &[&str] = &[
    "mp4", "mov", "m4v", "avi", "mkv", "3gp", "webm", "mts", "m2ts", "ts", "mpg",
];

pub fn is_media_extension(ext: &str) -> bool {
    let ext = ext.to_ascii_lowercase();
    IMAGE_EXTENSIONS.contains(&ext.as_str()) || VIDEO_EXTENSIONS.contains(&ext.as_str())
}

pub fn is_video_extension(ext: &str) -> bool {
    VIDEO_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str())
}

/// What one look at an album finds, before opening any file.
#[derive(Debug, Default)]
pub struct Album {
    /// Not sorted.
    pub items: Vec<MediaItem>,
    /// Every folder below the root, relative to it and with `/`.
    pub subfolders: Vec<String>,
    /// Whether `items` includes the subfolders.
    pub recursive: bool,
    /// Files below the root that are not in `items`.
    pub subfolder_media: usize,
    pub own: OwnFiles,
}

/// What the app has inside an album.
#[derive(Debug, Default, Clone)]
pub struct OwnFiles {
    /// Every `.quick-media-organizer`, wherever it is.
    pub folders: Vec<PathBuf>,
    /// Files that an operation leaves next to the user's while it lasts.
    pub unfinished: Vec<PathBuf>,
}

#[derive(Default)]
struct Found {
    files: Vec<FoundFile>,
    folders: Vec<String>,
    own: OwnFiles,
}

/// Which files of an album are for review.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Root,
    /// The root, unless all there is to review is in the subfolders.
    RootIfAny,
    WithSubfolders,
}

struct FoundFile {
    path: PathBuf,
    in_root: bool,
    size: u64,
    modified: Option<SystemTime>,
}

impl FoundFile {
    fn read(path: PathBuf) -> Self {
        let meta = fs::metadata(&path).ok();
        Self {
            in_root: true,
            size: meta.as_ref().map_or(0, fs::Metadata::len),
            modified: meta.and_then(|meta| meta.modified().ok()),
            path,
        }
    }

    fn extension(&self) -> String {
        self.path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase()
    }

    fn is_video(&self) -> bool {
        is_video_extension(&self.extension())
    }
}

/// Reads the whole tree, once.
pub fn read_album(root: &Path, scope: Scope) -> Result<Album, String> {
    let Found {
        files,
        folders: subfolders,
        own,
    } = walk(root, usize::MAX)?;
    let below = files.iter().filter(|file| !file.in_root).count();
    let recursive = match scope {
        Scope::Root => false,
        Scope::RootIfAny => below > 0 && below == files.len(),
        Scope::WithSubfolders => true,
    };
    Ok(Album {
        items: group_live_photos(files.into_iter().filter(|file| recursive || file.in_root)),
        subfolders,
        recursive,
        subfolder_media: if recursive { 0 } else { below },
        own,
    })
}

/// Only what the app has in the tree of `root`.
pub fn find_own_files(root: &Path) -> Result<OwnFiles, String> {
    Ok(walk(root, usize::MAX)?.own)
}

/// The media and the folders below `root`, without entering the ones the app
/// ignores. On Windows size and date come with the listing, so no file is
/// touched.
fn walk(root: &Path, max_depth: usize) -> Result<Found, String> {
    #[cfg(test)]
    walks::count();

    let mut found = Found::default();
    let mut own_folders = Vec::new();
    let entries = WalkDir::new(root)
        .max_depth(max_depth)
        .into_iter()
        .filter_entry(|entry| {
            if entry.file_type().is_dir() && entry.file_name() == APP_FOLDER_NAME {
                own_folders.push(entry.path().to_path_buf());
            }
            keeps_walking(entry)
        });
    for entry in entries {
        #[cfg(test)]
        walks::count_entry();
        let entry = match entry {
            Ok(entry) => entry,
            // Reported rather than swallowed: an unreadable folder must not
            // look like an empty one.
            Err(error) if error.depth() == 0 => {
                return Err(format!("Cannot read {}: {error}", root.display()))
            }
            Err(_) => continue,
        };
        if entry.depth() == 0 {
            continue;
        }
        let path = entry.path();
        if entry.file_type().is_dir() {
            if let Ok(relative) = path.strip_prefix(root) {
                found
                    .folders
                    .push(relative.to_string_lossy().replace('\\', "/"));
            }
            continue;
        }
        if is_unfinished(path) {
            if entry.file_type().is_file() {
                found.own.unfinished.push(entry.into_path());
            }
            continue;
        }
        if !is_supported_file(path) {
            continue;
        }
        let meta = if entry.file_type().is_symlink() {
            fs::metadata(path).ok()
        } else {
            entry.metadata().ok()
        };
        if let Some(meta) = meta.filter(fs::Metadata::is_file) {
            found.files.push(FoundFile {
                in_root: entry.depth() == 1,
                size: meta.len(),
                modified: meta.modified().ok(),
                path: entry.into_path(),
            });
        }
    }
    found.folders.sort();
    found.own.folders = own_folders;
    Ok(found)
}

/// Skips an ignored folder *and everything under it*, so the app's own
/// `.quick-media-organizer/backups` never shows up as a destination.
fn keeps_walking(entry: &walkdir::DirEntry) -> bool {
    entry.depth() == 0
        || !entry
            .file_name()
            .to_str()
            .is_some_and(|name| IGNORED_FOLDER_NAMES.contains(&name))
}

/// How many times this thread has gone through a folder, and past how many
/// files and folders.
#[cfg(test)]
pub mod walks {
    use std::cell::Cell;

    thread_local!(static SEEN: Cell<(usize, usize)> = const { Cell::new((0, 0)) });

    pub(super) fn count() {
        let (walks, entries) = SEEN.get();
        SEEN.set((walks + 1, entries));
    }

    pub(super) fn count_entry() {
        let (walks, entries) = SEEN.get();
        SEEN.set((walks, entries + 1));
    }

    pub fn during<T>(work: impl FnOnce() -> T) -> (usize, usize, T) {
        SEEN.set((0, 0));
        let result = work();
        let (walks, entries) = SEEN.get();
        (walks, entries, result)
    }
}

/// The media of a folder that is not being opened as an album.
pub fn scan_folder(root: &Path, recursive: bool) -> Result<Vec<MediaItem>, String> {
    let found = walk(root, if recursive { usize::MAX } else { 1 })?;
    let mut items = group_live_photos(found.files);
    sort_items(&mut items, SortMode::ExifDate);
    Ok(items)
}

pub fn build_media_item_from_paths(paths: &[String]) -> MediaItem {
    let files: Vec<_> = paths
        .iter()
        .map(|path| FoundFile::read(path.into()))
        .collect();
    let is_pair = files.len() >= 2
        && files.iter().any(FoundFile::is_video)
        && files.iter().any(|file| !file.is_video());
    let kind = if is_pair {
        MediaKind::LivePhoto
    } else {
        MediaKind::Single
    };
    build_media_item(&files, kind)
}

pub fn enrich_item_metadata(item: &mut MediaItem) {
    if item.exif_date.is_some() && item.width.is_some() && item.height.is_some() {
        return;
    }

    let primary = PathBuf::from(&item.paths[0]);
    if item.is_video {
        return;
    }

    let exif = read_exif_fields(&primary);
    if item.exif_date.is_none() {
        item.exif_date = exif.exif_date;
    }
    if item.width.is_none() {
        item.width = exif.width;
    }
    if item.height.is_none() {
        item.height = exif.height;
    }
}

/// What else is known about the file goes when it is not the same any more. Its
/// date stays: it decides the place in the queue.
pub fn refresh_item_size(item: &mut MediaItem) {
    let previous = item.size_bytes;
    item.size_bytes = item
        .paths
        .iter()
        .filter_map(|path| fs::metadata(path).ok())
        .map(|meta| meta.len())
        .sum();
    if item.size_bytes != previous {
        (item.width, item.height, item.duration_ms) = (None, None, None);
    }
}

pub fn diagnose_media_file(path: &Path) -> crate::models::MediaFileDiagnosis {
    let size_bytes = fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);

    if size_bytes == 0 {
        return crate::models::MediaFileDiagnosis {
            issue: "empty".into(),
            size_bytes,
        };
    }

    let mut header = [0u8; 16];
    let read_len = File::open(path)
        .and_then(|mut file| file.read(&mut header))
        .unwrap_or(0);

    if read_len < 4 {
        return crate::models::MediaFileDiagnosis {
            issue: "too_small".into(),
            size_bytes,
        };
    }

    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();

    if matches!(extension.as_str(), "jpg" | "jpeg") && !looks_like_jpeg(&header) {
        return crate::models::MediaFileDiagnosis {
            issue: "content_mismatch".into(),
            size_bytes,
        };
    }

    if extension == "png" && header[0..4] != [0x89, 0x50, 0x4E, 0x47] {
        return crate::models::MediaFileDiagnosis {
            issue: "content_mismatch".into(),
            size_bytes,
        };
    }

    if matches!(extension.as_str(), "heic" | "heif") && !looks_like_heif(&header) {
        return crate::models::MediaFileDiagnosis {
            issue: "content_mismatch".into(),
            size_bytes,
        };
    }

    crate::models::MediaFileDiagnosis {
        issue: "unknown".into(),
        size_bytes,
    }
}

fn looks_like_jpeg(header: &[u8]) -> bool {
    header.len() >= 3 && header[0] == 0xFF && header[1] == 0xD8 && header[2] == 0xFF
}

fn looks_like_heif(header: &[u8]) -> bool {
    header.len() >= 12 && &header[4..8] == b"ftyp"
}

fn is_unfinished(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            OWN_FILE_PREFIXES
                .iter()
                .any(|prefix| name.starts_with(prefix))
        })
}

fn is_supported_file(path: &Path) -> bool {
    !is_unfinished(path)
        && path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(is_media_extension)
        && !is_typescript(path)
}

/// `.ts` is also the extension of TypeScript code. Video packets start with a
/// fixed byte, after four more in some recorders.
fn is_typescript(path: &Path) -> bool {
    let is_ts = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("ts"));
    let mut header = [0u8; 5];
    is_ts
        && File::open(path)
            .and_then(|mut file| file.read_exact(&mut header))
            .map_or(true, |()| header[0] != 0x47 && header[4] != 0x47)
}

/// A photo and a video with the same name in the same folder are one item.
fn group_live_photos(files: impl IntoIterator<Item = FoundFile>) -> Vec<MediaItem> {
    let mut groups: HashMap<PathBuf, Vec<FoundFile>> = HashMap::new();
    for file in files {
        groups
            .entry(file.path.with_extension(""))
            .or_default()
            .push(file);
    }

    let mut items = Vec::with_capacity(groups.len());
    for mut group in groups.into_values() {
        let image = group.iter().rposition(|file| !file.is_video());
        let video = group.iter().rposition(FoundFile::is_video);
        if let (Some(image), Some(video)) = (image, video) {
            // The later one first, so the other keeps its place.
            let later = group.remove(image.max(video));
            let earlier = group.remove(image.min(video));
            let pair = if image > video {
                [later, earlier]
            } else {
                [earlier, later]
            };
            items.push(build_media_item(&pair, MediaKind::LivePhoto));
        }
        items.extend(
            group
                .into_iter()
                .map(|file| build_media_item(&[file], MediaKind::Single)),
        );
    }
    items
}

pub fn is_media_path(path: &Path) -> bool {
    let extension = path.extension().and_then(|extension| extension.to_str());
    extension.is_some_and(is_media_extension)
}

/// The items that these files are, as in a scan. Not sorted.
pub fn group_paths(paths: impl IntoIterator<Item = PathBuf>) -> Vec<MediaItem> {
    group_live_photos(paths.into_iter().map(FoundFile::read))
}

/// The first file is the one that is shown.
fn build_media_item(files: &[FoundFile], kind: MediaKind) -> MediaItem {
    let primary = &files[0];
    let extension = primary.extension();
    MediaItem {
        id: primary.path.to_string_lossy().to_string(),
        paths: files
            .iter()
            .map(|file| file.path.to_string_lossy().to_string())
            .collect(),
        file_name: primary
            .path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
            .to_string(),
        exif_date: None,
        modified_at: primary.modified.map(|time| {
            DateTime::<Utc>::from(time)
                .format("%Y-%m-%d %H:%M:%S")
                .to_string()
        }),
        size_bytes: files.iter().map(|file| file.size).sum(),
        is_video: is_video_extension(&extension),
        extension,
        kind,
        width: None,
        height: None,
        duration_ms: None,
    }
}

struct ExifFields {
    exif_date: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
}

fn read_exif_fields(path: &Path) -> ExifFields {
    let mut exif_date = None;
    let mut width = None;
    let mut height = None;

    if let Ok(file) = fs::File::open(path) {
        if let Ok(exif) =
            exif::Reader::new().read_from_container(&mut std::io::BufReader::new(file))
        {
            if let Some(field) = exif.get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY) {
                exif_date = Some(field.display_value().to_string());
            }
            if let Some(field) = exif.get_field(exif::Tag::PixelXDimension, exif::In::PRIMARY) {
                width = field.value.get_uint(0);
            }
            if let Some(field) = exif.get_field(exif::Tag::PixelYDimension, exif::In::PRIMARY) {
                height = field.value.get_uint(0);
            }
        }
    }

    ExifFields {
        exif_date,
        width,
        height,
    }
}

fn sort_date(item: &MediaItem) -> Option<&String> {
    item.exif_date.as_ref().or(item.modified_at.as_ref())
}

pub fn sort_items(items: &mut [MediaItem], mode: SortMode) {
    items.sort_by(|a, b| compare_items(a, b, mode));
}

pub fn compare_items(a: &MediaItem, b: &MediaItem, mode: SortMode) -> Ordering {
    let by_name = || (&a.file_name, &a.id).cmp(&(&b.file_name, &b.id));
    match mode {
        SortMode::FileName => {
            (a.file_name.to_lowercase(), &a.id).cmp(&(b.file_name.to_lowercase(), &b.id))
        }
        SortMode::ModifiedDate => a.modified_at.cmp(&b.modified_at).then_with(by_name),
        SortMode::ExifDate => sort_date(a).cmp(&sort_date(b)).then_with(by_name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes each file, with its folders.
    fn album(files: &[&str]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for file in files {
            let path = dir.path().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "media").unwrap();
        }
        dir
    }

    fn names(items: &[MediaItem]) -> Vec<&str> {
        let mut names: Vec<_> = items.iter().map(|item| item.file_name.as_str()).collect();
        names.sort_unstable();
        names
    }

    #[test]
    fn one_walk_finds_everything_about_an_album() {
        let dir = album(&["a.jpg", "notes.txt", "trip/b.jpg", "trip/day 1/c.mp4"]);
        let (walks, _, found) = walks::during(|| read_album(dir.path(), Scope::Root).unwrap());
        assert_eq!(walks, 1);
        assert_eq!(names(&found.items), ["a.jpg"]);
        assert_eq!(found.subfolders, ["trip", "trip/day 1"]);
        assert_eq!((found.recursive, found.subfolder_media), (false, 2));
    }

    #[test]
    fn an_album_with_everything_in_subfolders_includes_them() {
        let dir = album(&["trip/b.jpg", "trip/c.jpg"]);
        let (walks, _, found) = walks::during(|| read_album(dir.path(), Scope::RootIfAny).unwrap());
        assert_eq!(walks, 1);
        assert_eq!(names(&found.items), ["b.jpg", "c.jpg"]);
        assert_eq!((found.recursive, found.subfolder_media), (true, 0));
    }

    #[test]
    fn ignored_folders_are_never_entered() {
        let dir = album(&[
            "a.jpg",
            "_deleted/1.jpg",
            "trip/_deleted/2.jpg",
            ".quick-media-organizer/trim-backups/3.mp4",
        ]);
        let (_, entries, found) =
            walks::during(|| read_album(dir.path(), Scope::WithSubfolders).unwrap());
        assert_eq!(names(&found.items), ["a.jpg"]);
        assert_eq!(found.subfolders, ["trip"]);
        // The root, a.jpg and trip.
        assert_eq!(entries, 3);
    }

    #[test]
    fn a_folder_that_cannot_be_read_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        assert!(read_album(&dir.path().join("gone"), Scope::Root).is_err());
        assert!(scan_folder(&dir.path().join("gone"), true).is_err());
    }

    #[test]
    fn a_live_photo_is_a_pair_in_the_same_folder() {
        let dir = album(&["a/photo.jpg", "b/photo.jpg", "a/photo.mp4"]);
        let items = scan_folder(dir.path(), true).unwrap();
        assert_eq!(items.len(), 2);
        let live: Vec<_> = items
            .iter()
            .filter(|item| item.kind == MediaKind::LivePhoto)
            .collect();
        assert_eq!(live.len(), 1);
        assert!(live[0].paths[0].ends_with("photo.jpg") && live[0].paths[1].ends_with("photo.mp4"));
        assert_eq!(live[0].size_bytes, 10);
        assert!(!live[0].is_video);
    }

    /// A folder can be scanned while a trim or a batch writes into it.
    #[test]
    fn unfinished_results_are_not_media() {
        assert!(is_supported_file(Path::new("/album/clip.mp4")));
        assert!(!is_supported_file(Path::new("/album/.trim-tmp-clip.mp4")));
        assert!(!is_supported_file(Path::new("/album/.qmo-tmp-3.mp4")));
        assert!(!is_supported_file(Path::new("/album/.qmo-undo-1-a.mp4")));
        assert!(!is_supported_file(Path::new(
            "/album/.qmo-replacing-1-a.mp4"
        )));
    }

    #[test]
    fn what_shares_a_name_with_a_live_photo_is_not_lost() {
        let dir = album(&["photo.jpg", "photo.mp4", "photo.png", "photo (1).jpg"]);
        let items = scan_folder(dir.path(), false).unwrap();
        assert_eq!(items.iter().map(|item| item.paths.len()).sum::<usize>(), 4);
        assert_eq!(items.len(), 3);
    }

    #[test]
    fn camera_videos_are_found_and_code_is_not() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.mts", "b.M2TS", "c.webm", "d.mpg"] {
            fs::write(dir.path().join(name), b"video").unwrap();
        }
        fs::write(dir.path().join("e.ts"), b"G@\x11\x10\0\0").unwrap();
        fs::write(dir.path().join("main.ts"), b"import x from 'y';").unwrap();

        let items = scan_folder(dir.path(), false).unwrap();

        let mut names: Vec<_> = items.iter().map(|item| item.file_name.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, ["a.mts", "b.M2TS", "c.webm", "d.mpg", "e.ts"]);
        assert!(items.iter().all(|item| item.is_video));
    }
}

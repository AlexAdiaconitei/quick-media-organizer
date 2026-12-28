//! What is only known after opening a file: when it was taken, how large it is
//! and how long it lasts. Reading it takes from a moment to seconds per file,
//! so an album is shown before this is done and the answers are remembered.

use crate::cut;
use crate::media::is_video_extension;
use crate::models::MediaItem;
use crate::thumbnails::heif;
use crate::video::find_binary;
use chrono::{DateTime, Local};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::fs::{self, File};
use std::hash::{Hash, Hasher};
use std::io::{BufReader, Seek};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Each video starts a process, which must not compete with the one playing.
const VIDEO_READERS: usize = 2;
/// As many videos as are read while an album waits to be shown.
const QUICK_VIDEOS: usize = 12;
const SAVE_EVERY: Duration = Duration::from_secs(5);
const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaDetails {
    /// `2024-08-12 19:42:00`, in the time of the place where it was taken.
    pub captured_at: Option<String>,
    /// As shown, after any rotation stored in the file.
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_ms: Option<u64>,
}

impl MediaDetails {
    /// Nothing at all is known about a file that cannot be read.
    pub fn read(path: &Path) -> Self {
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if is_video_extension(&extension) {
            read_video(path).unwrap_or_default()
        } else {
            read_photo(path, &extension).unwrap_or_default()
        }
    }

    pub fn apply_to(&self, item: &mut MediaItem) {
        item.exif_date.clone_from(&self.captured_at);
        item.width = self.width;
        item.height = self.height;
        item.duration_ms = self.duration_ms;
    }
}

fn read_photo(path: &Path, extension: &str) -> Option<MediaDetails> {
    let mut file = BufReader::new(File::open(path).ok()?);
    let exif = exif::Reader::new().read_from_container(&mut file).ok();
    let field = |tag| exif.as_ref()?.get_field(tag, exif::In::PRIMARY);
    let number = |tag| field(tag)?.value.get_uint(0);

    let size = if matches!(extension, "heic" | "heif") {
        // The orientation in its EXIF is only a note: the file has its own.
        heif::displayed_size(path)
    } else {
        number(exif::Tag::PixelXDimension)
            .zip(number(exif::Tag::PixelYDimension))
            .filter(|(width, height)| *width > 0 && *height > 0)
            .or_else(|| {
                file.rewind().ok()?;
                let reader = image::ImageReader::new(&mut file);
                reader.with_guessed_format().ok()?.into_dimensions().ok()
            })
            .map(|(width, height)| {
                // From 5 on, the photo is shown on its side.
                match number(exif::Tag::Orientation) {
                    Some(5..=8) => (height, width),
                    _ => (width, height),
                }
            })
    };
    Some(MediaDetails {
        captured_at: field(exif::Tag::DateTimeOriginal)
            .map(|field| field.display_value().to_string())
            .filter(|date| is_real_date(date)),
        width: size.map(|(width, _)| width),
        height: size.map(|(_, height)| height),
        duration_ms: None,
    })
}

/// Cameras without a clock write zeros or spaces.
fn is_real_date(date: &str) -> bool {
    date.get(..4)
        .and_then(|year| year.parse::<u32>().ok())
        .is_some_and(|year| year > 0)
}

fn read_video(path: &Path) -> Option<MediaDetails> {
    let probe = cut::probe_media(path).ok()?;
    let on_its_side = probe.rotation.rem_euclid(180) == 90;
    let (width, height) = if on_its_side {
        (probe.height, probe.width)
    } else {
        (probe.width, probe.height)
    };
    Some(MediaDetails {
        captured_at: probe.captured_at.as_deref().and_then(local_capture_date),
        width: (width > 0).then_some(width),
        height: (height > 0).then_some(height),
        duration_ms: Some(probe.duration_ms),
    })
}

/// To the form of the photos, whose dates have no zone. iPhones say which one
/// they were in; the rest write UTC, taken to be recorded where this computer is.
fn local_capture_date(date: &str) -> Option<String> {
    const FORMAT: &str = "%Y-%m-%d %H:%M:%S";
    // MP4 counts from 1904 and some cameras leave the counter at zero.
    let plausible = |year: &str| year.parse::<u32>().is_ok_and(|year| year > 1970);
    if !date.get(..4).is_some_and(plausible) {
        return None;
    }
    if date.ends_with('Z') {
        let date = DateTime::parse_from_rfc3339(date).ok()?;
        return Some(date.with_timezone(&Local).format(FORMAT).to_string());
    }
    DateTime::parse_from_rfc3339(date)
        .or_else(|_| DateTime::parse_from_str(date, "%Y-%m-%dT%H:%M:%S%z"))
        .map(|date| date.format(FORMAT).to_string())
        .ok()
}

/// Everything known about an album, by file. An entry only counts while the
/// file has the size and date it had.
#[derive(Debug, Clone, Default)]
pub struct KnownDetails(HashMap<String, Entry>);

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
    size: u64,
    modified_at: Option<String>,
    details: MediaDetails,
}

impl KnownDetails {
    /// Fills in what is known and returns whether that was everything.
    pub fn apply_to(&self, items: &mut [MediaItem]) -> bool {
        let mut complete = true;
        for item in items {
            match self.get(item) {
                Some(details) => details.apply_to(item),
                None => complete = false,
            }
        }
        complete
    }

    fn get(&self, item: &MediaItem) -> Option<&MediaDetails> {
        self.0
            .get(&item.id)
            .filter(|entry| entry.size == item.size_bytes && entry.modified_at == item.modified_at)
            .map(|entry| &entry.details)
    }

    /// Files renamed by the app are still the same.
    pub fn rename(&mut self, old: &str, new: &str) {
        if let Some(entry) = self.0.remove(old) {
            self.0.insert(new.to_string(), entry);
        }
    }

    pub fn add(&mut self, others: Self) {
        self.0.extend(others.0);
    }

    pub fn captured_at(&self, id: &str) -> Option<String> {
        self.0.get(id)?.details.captured_at.clone()
    }

    fn read_photos(&mut self, items: &[MediaItem], cancel: &AtomicBool) {
        let found: Vec<_> = items
            .par_iter()
            .filter(|item| !item.is_video && self.get(item).is_none())
            .filter_map(|item| read_entry(item, cancel))
            .collect();
        self.0.extend(found);
    }

    fn read_videos(&mut self, videos: &[&MediaItem], cancel: &AtomicBool) {
        // Nothing would be found out, and it must not be remembered as such.
        if videos.is_empty() || find_binary("ffprobe").is_err() {
            return;
        }
        let next = AtomicUsize::new(0);
        let found = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            for _ in 0..VIDEO_READERS.min(videos.len()) {
                scope.spawn(|| {
                    while let Some(video) = videos.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let entry = read_entry(video, cancel);
                        found
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .extend(entry);
                    }
                });
            }
        });
        self.0
            .extend(found.into_inner().unwrap_or_else(PoisonError::into_inner));
    }
}

/// `None` when nobody wants it any more, or the file was moved meanwhile.
fn read_entry(item: &MediaItem, cancel: &AtomicBool) -> Option<(String, Entry)> {
    let path = Path::new(&item.paths[0]);
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    let details = MediaDetails::read(path);
    if details == MediaDetails::default() && !path.exists() {
        return None;
    }
    Some((item.id.clone(), Entry::new(item, details)))
}

impl Entry {
    fn new(item: &MediaItem, details: MediaDetails) -> Self {
        Self {
            size: item.size_bytes,
            modified_at: item.modified_at.clone(),
            details,
        }
    }
}

/// Reads the details of albums in the background.
#[derive(Default)]
pub struct AlbumDetails {
    cache: Option<DetailsCache>,
    on_ready: Option<Box<dyn Fn() + Send + Sync>>,
    /// Lets a test act while the details are on their way.
    #[cfg(test)]
    pub gate: Arc<std::sync::RwLock<()>>,
}

impl AlbumDetails {
    /// `on_ready` runs when a [`Reading`] nobody waits for has finished.
    pub fn new(cache_dir: &Path, on_ready: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            cache: Some(DetailsCache::new(cache_dir)),
            on_ready: Some(Box::new(on_ready)),
            #[cfg(test)]
            gate: Arc::default(),
        }
    }

    pub fn load(&self, album: &Path) -> KnownDetails {
        let cache = self.cache.as_ref();
        cache.map_or_else(KnownDetails::default, |cache| cache.load(album))
    }

    fn save(&self, album: &Path, known: &KnownDetails, items: &[MediaItem]) {
        if let Some(cache) = &self.cache {
            cache.save(album, known, items);
        }
    }

    /// Opens the files of `items` that are not in `known`.
    pub fn read(
        self: &Arc<Self>,
        album: &Path,
        items: Vec<MediaItem>,
        mut known: KnownDetails,
    ) -> Reading {
        let shared = Arc::new(Shared::default());
        let reading = Reading {
            shared: Arc::clone(&shared),
            renamed: Vec::new(),
        };
        let (service, album) = (Arc::clone(self), album.to_path_buf());
        std::thread::spawn(move || {
            #[cfg(test)]
            drop(service.gate.read());
            // Photos first: they are quick, and most of the album.
            known.read_photos(&items, &shared.cancelled);
            let videos: Vec<_> = items
                .iter()
                .filter(|item| item.is_video && known.get(item).is_none())
                .collect();
            if !videos.is_empty() {
                let mut progress = shared.lock();
                progress.found = Some(known.clone());
                progress.is_slow = videos.len() > QUICK_VIDEOS;
                drop(progress);
                shared.changed.notify_all();
            }
            // Saved along the way: the app can be closed at any time.
            let mut saved_at = None::<Instant>;
            for some in videos.chunks(QUICK_VIDEOS) {
                if saved_at.is_none_or(|at| at.elapsed() > SAVE_EVERY) {
                    service.save(&album, &known, &items);
                    saved_at = Some(Instant::now());
                }
                known.read_videos(some, &shared.cancelled);
            }
            // Also when cancelled, to go on from here the next time.
            service.save(&album, &known, &items);
            let mut progress = shared.lock();
            progress.found = Some(known);
            progress.finished = true;
            let is_expected = progress.has_waiter;
            drop(progress);
            shared.changed.notify_all();
            if let Some(on_ready) = &service.on_ready {
                if !is_expected && !shared.cancelled.load(Ordering::Relaxed) {
                    on_ready();
                }
            }
        });
        reading
    }
}

/// The details of an album on their way. Dropping it stops them.
pub struct Reading {
    shared: Arc<Shared>,
    /// Files that changed name since it started, in order.
    renamed: Vec<(String, String)>,
}

#[derive(Default)]
struct Shared {
    cancelled: AtomicBool,
    progress: Mutex<Progress>,
    changed: Condvar,
}

#[derive(Default)]
struct Progress {
    found: Option<KnownDetails>,
    finished: bool,
    /// Only videos are left, too many to wait for.
    is_slow: bool,
    has_waiter: bool,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Progress> {
        self.progress.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Reading {
    /// Waits for the end, but not longer than `limit`, nor when it is clear that
    /// it will not come in time. Returns what there is
    /// and whether it is everything. If it is not, `on_ready` will tell.
    pub fn wait(&self, limit: Duration) -> (KnownDetails, bool) {
        #[cfg(test)]
        waits::begins();
        let deadline = Instant::now() + limit;
        let mut progress = self.shared.lock();
        progress.has_waiter = true;
        while !progress.finished && !progress.is_slow {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            let woken = self.shared.changed.wait_timeout(progress, left);
            progress = woken.unwrap_or_else(PoisonError::into_inner).0;
        }
        progress.has_waiter = false;
        (
            progress.found.clone().unwrap_or_default(),
            progress.finished,
        )
    }

    pub fn finished(&self) -> Option<KnownDetails> {
        let progress = self.shared.lock();
        let mut found = progress.found.clone().filter(|_| progress.finished)?;
        for (old, new) in &self.renamed {
            found.rename(old, new);
        }
        Some(found)
    }

    pub fn rename(&mut self, old: &str, new: &str) {
        self.renamed.push((old.to_string(), new.to_string()));
    }
}

/// Lets a test look around when its own thread starts to wait for the details.
#[cfg(test)]
pub mod waits {
    use std::cell::RefCell;

    thread_local! {
        static LOOK: RefCell<Option<Box<dyn FnMut()>>> = const { RefCell::new(None) };
    }

    pub fn during<T>(look: impl FnMut() + 'static, act: impl FnOnce() -> T) -> T {
        LOOK.set(Some(Box::new(look)));
        let result = act();
        LOOK.set(None);
        result
    }

    pub(super) fn begins() {
        LOOK.with_borrow_mut(|look| {
            if let Some(look) = look {
                look();
            }
        });
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        self.shared.cancelled.store(true, Ordering::Relaxed);
    }
}

/// [`KnownDetails`] on disk, a file per album. Losing one only costs reading
/// the album again.
pub struct DetailsCache {
    dir: PathBuf,
    /// An album left and opened again has two readings for a moment.
    writing: Mutex<()>,
}

#[derive(Serialize, Deserialize)]
struct Saved {
    schema_version: u32,
    files: HashMap<String, Entry>,
}

impl DetailsCache {
    pub fn new(cache_dir: &Path) -> Self {
        Self {
            dir: cache_dir.join("details"),
            writing: Mutex::new(()),
        }
    }

    pub fn load(&self, album: &Path) -> KnownDetails {
        let saved = fs::read(self.file(album))
            .ok()
            .and_then(|content| serde_json::from_slice::<Saved>(&content).ok())
            .filter(|saved| saved.schema_version == SCHEMA_VERSION);
        KnownDetails(saved.map(|saved| saved.files).unwrap_or_default())
    }

    /// Only what is still in the album is kept.
    pub fn save(&self, album: &Path, known: &KnownDetails, items: &[MediaItem]) {
        let files = items
            .iter()
            .filter_map(|item| Some((item.id.clone(), known.0.get(&item.id)?.clone())))
            .collect();
        let saved = Saved {
            schema_version: SCHEMA_VERSION,
            files,
        };
        if let Err(error) = self.write(&self.file(album), &saved) {
            eprintln!(
                "[QMO] Could not save the details of {}: {error}",
                album.display()
            );
        }
    }

    fn write(&self, file: &Path, saved: &Saved) -> std::io::Result<()> {
        let _turn = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        fs::create_dir_all(&self.dir)?;
        let partial = file.with_extension(format!("{}.part", std::process::id()));
        fs::write(&partial, serde_json::to_vec(saved)?)?;
        fs::rename(partial, file)
    }

    fn file(&self, album: &Path) -> PathBuf {
        let mut hasher = DefaultHasher::new();
        album.hash(&mut hasher);
        self.dir.join(format!("{:016x}.json", hasher.finish()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::scan_folder;
    use crate::video::{find_binary, no_window_command};

    fn write_photo(path: &Path, orientation: u8) {
        use image::ImageEncoder;
        let mut encoded = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new(&mut encoded);
        // One IFD with the orientation and a link to another with the date.
        let mut tiff = b"II*\0\x08\0\0\0\x02\0\x12\x01\x03\0\x01\0\0\0".to_vec();
        tiff.extend([orientation, 0, 0, 0]);
        tiff.extend(b"\x69\x87\x04\0\x01\0\0\0\x26\0\0\0\0\0\0\0");
        tiff.extend(b"\x01\0\x03\x90\x02\0\x14\0\0\0\x38\0\0\0\0\0\0\0");
        tiff.extend(b"2024:08:12 19:42:00\0");
        encoder.set_exif_metadata(tiff).unwrap();
        encoder.encode_image(&image::RgbImage::new(60, 40)).unwrap();
        fs::write(path, encoded).unwrap();
    }

    #[test]
    fn a_photo_tells_its_date_and_its_size_as_shown() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.jpg");
        write_photo(&path, 6);
        let expected = MediaDetails {
            captured_at: Some("2024-08-12 19:42:00".into()),
            width: Some(40),
            height: Some(60),
            duration_ms: None,
        };
        assert_eq!(MediaDetails::read(&path), expected);
    }

    #[test]
    fn a_heic_tells_the_size_of_the_whole_photo() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.heic");
        fs::write(&path, heif::tiled_and_rotated(1)).unwrap();
        let details = MediaDetails::read(&path);
        assert_eq!((details.width, details.height), (Some(1400), Some(2048)));
    }

    #[test]
    fn an_unreadable_file_tells_nothing() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.jpg", "a.mp4", "a.heic"] {
            let path = dir.path().join(name);
            fs::write(&path, "nothing").unwrap();
            assert_eq!(MediaDetails::read(&path), MediaDetails::default());
        }
    }

    /// The defect: videos had no date of their own, size or duration.
    #[test]
    fn a_video_tells_its_date_size_and_duration() {
        let Ok(ffmpeg) = find_binary("ffmpeg") else {
            eprintln!("skipping: ffmpeg not installed");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.mov");
        let status = no_window_command(&ffmpeg)
            .args(["-v", "error", "-f", "lavfi", "-i"])
            .arg("color=red:size=320x180:rate=25:duration=2")
            .args(["-movflags", "use_metadata_tags", "-metadata"])
            .arg("com.apple.quicktime.creationdate=2024-08-12T19:42:00+0900")
            .arg(&path)
            .status()
            .unwrap();
        assert!(status.success());
        let expected = MediaDetails {
            captured_at: Some("2024-08-12 19:42:00".into()),
            width: Some(320),
            height: Some(180),
            duration_ms: Some(2000),
        };
        assert_eq!(MediaDetails::read(&path), expected);
    }

    #[test]
    fn video_dates_become_local_time() {
        let utc = "2024-08-12T19:42:00.000000Z";
        let here = DateTime::parse_from_rfc3339(utc)
            .unwrap()
            .with_timezone(&Local)
            .naive_local()
            .to_string();
        assert_eq!(local_capture_date(utc), Some(here));
        let with_zone = Some("2024-08-12 19:42:00".to_string());
        assert_eq!(local_capture_date("2024-08-12T19:42:00+0200"), with_zone);
        assert_eq!(local_capture_date("2024-08-12T19:42:00-05:00"), with_zone);
    }

    #[test]
    fn a_camera_without_a_clock_has_no_date() {
        assert_eq!(local_capture_date("1904-01-01T00:00:00.000000Z"), None);
        assert_eq!(local_capture_date("1970-01-01T00:00:00Z"), None);
        assert_eq!(local_capture_date(""), None);
        assert!(!is_real_date("0000-00-00 00:00:00"));
    }

    #[test]
    fn a_second_visit_only_opens_what_changed() {
        let dir = tempfile::tempdir().unwrap();
        let album = dir.path().join("album");
        fs::create_dir(&album).unwrap();
        for name in ["a.jpg", "b.jpg"] {
            write_photo(&album.join(name), 1);
        }
        let cache = DetailsCache::new(&dir.path().join("cache"));
        let wanted = AtomicBool::new(false);

        let mut items = scan_folder(&album, false).unwrap();
        let mut known = cache.load(&album);
        assert!(!known.apply_to(&mut items));
        known.read_photos(&items, &wanted);
        assert!(known.apply_to(&mut items));
        cache.save(&album, &known, &items);

        let mut items = scan_folder(&album, false).unwrap();
        assert!(cache.load(&album).apply_to(&mut items));
        assert!(items.iter().all(|item| item.exif_date.is_some()));

        fs::write(album.join("b.jpg"), "changed").unwrap();
        let mut items = scan_folder(&album, false).unwrap();
        assert!(!cache.load(&album).apply_to(&mut items));
    }

    #[test]
    fn leaving_the_album_stops_the_reading() {
        let dir = tempfile::tempdir().unwrap();
        write_photo(&dir.path().join("a.jpg"), 1);
        let items = scan_folder(dir.path(), false).unwrap();
        let mut known = KnownDetails::default();
        known.read_photos(&items, &AtomicBool::new(true));
        assert!(known.0.is_empty());
    }

    #[test]
    fn who_waits_gets_the_details_and_who_does_not_is_told() {
        let dir = tempfile::tempdir().unwrap();
        write_photo(&dir.path().join("a.jpg"), 1);
        let mut items = scan_folder(dir.path(), false).unwrap();
        let (told, ready) = std::sync::mpsc::channel();
        let details = Arc::new(AlbumDetails::new(&dir.path().join("cache"), move || {
            let _ = told.send(());
        }));

        let reading = details.read(dir.path(), items.clone(), KnownDetails::default());
        let (_, is_everything) = reading.wait(Duration::ZERO);
        if !is_everything {
            ready.recv_timeout(Duration::from_secs(10)).unwrap();
        }
        assert!(reading.finished().unwrap().apply_to(&mut items));

        let reading = details.read(dir.path(), items.clone(), KnownDetails::default());
        let (found, is_everything) = reading.wait(Duration::from_secs(10));
        assert!(is_everything && found.apply_to(&mut items));
    }

    #[test]
    fn nobody_waits_for_a_lot_of_videos() {
        if find_binary("ffprobe").is_err() {
            eprintln!("skipping: ffprobe not installed");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        write_photo(&dir.path().join("a.jpg"), 1);
        for number in 0..60 {
            fs::write(dir.path().join(format!("{number}.mp4")), "video").unwrap();
        }
        let items = scan_folder(dir.path(), false).unwrap();
        let photo = items.iter().find(|item| !item.is_video).unwrap().id.clone();
        let details = Arc::new(AlbumDetails::default());
        let reading = details.read(dir.path(), items, KnownDetails::default());
        let (found, is_everything) = reading.wait(Duration::from_secs(60));
        assert!(!is_everything);
        assert!(found.captured_at(&photo).is_some());
    }

    #[test]
    fn a_file_renamed_while_it_is_read_keeps_its_details() {
        let dir = tempfile::tempdir().unwrap();
        write_photo(&dir.path().join("a.jpg"), 1);
        let items = scan_folder(dir.path(), false).unwrap();
        let details = Arc::new(AlbumDetails::default());
        let mut reading = details.read(dir.path(), items.clone(), KnownDetails::default());
        reading.wait(Duration::from_secs(10));
        reading.rename(&items[0].id, "b.jpg");
        assert!(reading.finished().unwrap().captured_at("b.jpg").is_some());
    }
}

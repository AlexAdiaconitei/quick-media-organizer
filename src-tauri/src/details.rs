//! What is only known after opening a file: when it was taken, how large it is
//! and how long it lasts. Reading it takes from a moment to seconds per file,
//! so an album is shown before this is done and the answers are remembered.

use crate::media::is_video_extension;
use crate::models::MediaItem;
use crate::thumbnails::heif;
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
use std::sync::Mutex;

/// Each video starts a process, which must not compete with the one playing.
const VIDEO_READERS: usize = 2;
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
    let probe = probe::probe_media(path).ok()?;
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
#[derive(Debug, Default)]
pub struct KnownDetails(HashMap<String, Entry>);

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
    size: u64,
    modified_at: Option<String>,
    details: MediaDetails,
}

impl KnownDetails {
    pub fn from_items(items: &[MediaItem]) -> Self {
        let has_details = |item: &&MediaItem| item.width.is_some() || item.exif_date.is_some();
        Self(
            items
                .iter()
                .filter(has_details)
                .map(|item| {
                    let details = MediaDetails {
                        captured_at: item.exif_date.clone(),
                        width: item.width,
                        height: item.height,
                        duration_ms: item.duration_ms,
                    };
                    (item.id.clone(), Entry::new(item, details))
                })
                .collect(),
        )
    }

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

    /// Opens the files of `items` that are not known yet, photos first because
    /// they are quick. `None` when cancelled.
    pub fn read_missing(&mut self, items: &[MediaItem], cancel: &AtomicBool) -> Option<()> {
        let missing = items.iter().filter(|item| self.get(item).is_none());
        let (videos, photos): (Vec<_>, Vec<_>) = missing.partition(|item| item.is_video);
        let read = |item: &MediaItem| {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let details = MediaDetails::read(Path::new(&item.paths[0]));
            Some((item.id.clone(), Entry::new(item, details)))
        };

        let mut found: Vec<_> = photos.into_par_iter().filter_map(read).collect();
        let next = AtomicUsize::new(0);
        let from_videos = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            for _ in 0..VIDEO_READERS.min(videos.len()) {
                scope.spawn(|| {
                    while let Some(video) = videos.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let entry = read(video);
                        if let Ok(mut entries) = from_videos.lock() {
                            entries.extend(entry);
                        }
                    }
                });
            }
        });
        found.extend(from_videos.into_inner().unwrap_or_default());
        self.0.extend(found);
        (!cancel.load(Ordering::Relaxed)).then_some(())
    }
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

/// [`KnownDetails`] on disk, a file per album. Losing one only costs reading
/// the album again.
pub struct DetailsCache {
    dir: PathBuf,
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

/// Stands in for `cut::probe_media` until that module is in `main`.
mod probe {
    use crate::video::{find_binary, no_window_command};
    use serde_json::Value;
    use std::path::Path;

    pub struct MediaProbe {
        pub duration_ms: u64,
        pub width: u32,
        pub height: u32,
        pub rotation: i32,
        pub captured_at: Option<String>,
    }

    pub fn probe_media(path: &Path) -> Result<MediaProbe, String> {
        let output = no_window_command(&find_binary("ffprobe")?)
            .args([
                "-v",
                "error",
                "-show_format",
                "-show_streams",
                "-of",
                "json",
            ])
            .arg(path)
            .output()
            .map_err(|error| error.to_string())?;
        let json: Value =
            serde_json::from_slice(&output.stdout).map_err(|error| error.to_string())?;
        let video = json["streams"]
            .as_array()
            .and_then(|streams| {
                streams
                    .iter()
                    .find(|stream| stream["codec_type"] == "video")
            })
            .ok_or("The file has no video track.")?;
        let tags = &json["format"]["tags"];
        let duration = json["format"]["duration"]
            .as_str()
            .and_then(|duration| duration.parse::<f64>().ok())
            .ok_or("Could not read the video duration.")?;
        Ok(MediaProbe {
            duration_ms: (duration * 1000.0).round() as u64,
            width: video["width"].as_u64().unwrap_or(0) as u32,
            height: video["height"].as_u64().unwrap_or(0) as u32,
            rotation: video["side_data_list"]
                .as_array()
                .and_then(|list| list.iter().find_map(|data| data["rotation"].as_i64()))
                .unwrap_or(0) as i32,
            captured_at: tags["com.apple.quicktime.creationdate"]
                .as_str()
                .or(tags["creation_time"].as_str())
                .map(str::to_string),
        })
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
        known.read_missing(&items, &wanted).unwrap();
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
        assert_eq!(known.read_missing(&items, &AtomicBool::new(true)), None);
        assert!(known.0.is_empty());
    }
}

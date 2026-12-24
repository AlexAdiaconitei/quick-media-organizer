//! Turns a photo or a video into a JPEG the webview can show.

use super::heif;
use crate::media::is_video_extension;
use crate::video::{find_binary, no_window_command};
use image::codecs::jpeg::JpegEncoder;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageEncoder, ImageReader, Limits};
use std::io::{Cursor, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Longest side of a thumbnail.
const THUMBNAIL_EDGE: u32 = 400;
const THUMBNAIL_QUALITY: u8 = 80;
const FULL_QUALITY: u8 = 90;
/// More than any camera needs, and low enough for several at once.
const MAX_DECODED_BYTES: u64 = 1024 * 1024 * 1024;
/// A file on a drive that stopped answering must not hold a worker for ever.
const FFMPEG_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// Nobody wants the result any more.
    Cancelled,
    /// Videos and HEIC need ffmpeg and it is not installed.
    NoFfmpeg,
    Unreadable(String),
}

impl Failure {
    /// What the window gets; the wording is in `src/lib/i18n`.
    pub fn key(&self) -> &'static str {
        match self {
            Self::Cancelled => "cancelled",
            Self::NoFfmpeg => "noFfmpeg",
            Self::Unreadable(_) => "unreadable",
        }
    }

    fn unreadable(error: impl ToString) -> Self {
        Self::Unreadable(error.to_string())
    }
}

impl From<std::io::Error> for Failure {
    fn from(error: std::io::Error) -> Self {
        Self::unreadable(error)
    }
}

pub fn needs_ffmpeg(path: &Path) -> bool {
    let extension = extension(path);
    is_heif(&extension) || is_video_extension(&extension)
}

/// Whether the webview cannot draw this photo itself. WebView2 has no HEIC
/// decoder even with the Windows extensions installed; WebKit on macOS does.
pub fn needs_converting(path: &Path) -> bool {
    let extension = extension(path);
    !cfg!(target_os = "macos")
        && (is_heif(&extension) || matches!(extension.as_str(), "tif" | "tiff"))
}

pub fn thumbnail(source: &Path, cancel: &AtomicBool) -> Result<Vec<u8>, Failure> {
    let extension = extension(source);
    if is_video_extension(&extension) {
        return video_frame(source, cancel);
    }
    let image = if is_heif(&extension) {
        decode(&photo_as_jpeg(source, Priority::Background, cancel)?)?
    } else {
        match open(source) {
            Ok(image) => image,
            Err(failure) => decode(&with_ffmpeg(source, Priority::Background, cancel, failure)?)?,
        }
    };
    image.encode(Some(THUMBNAIL_EDGE), THUMBNAIL_QUALITY)
}

/// The whole photo, for the large view.
pub fn full_size(source: &Path, cancel: &AtomicBool) -> Result<Vec<u8>, Failure> {
    if is_heif(&extension(source)) {
        return photo_as_jpeg(source, Priority::Normal, cancel);
    }
    match open(source) {
        Ok(image) => image.encode(None, FULL_QUALITY),
        Err(failure) => with_ffmpeg(source, Priority::Normal, cancel, failure),
    }
}

/// Second chance for a photo of a variant, or with an extension, that the
/// decoder in Rust does not know.
fn with_ffmpeg(
    source: &Path,
    priority: Priority,
    cancel: &AtomicBool,
    failure: Failure,
) -> Result<Vec<u8>, Failure> {
    match photo_as_jpeg(source, priority, cancel) {
        // Installing it might not help, so that is not the advice to give.
        Err(Failure::NoFfmpeg) => Err(failure),
        result => result,
    }
}

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

fn is_heif(extension: &str) -> bool {
    matches!(extension, "heic" | "heif")
}

struct Decoded {
    pixels: DynamicImage,
    orientation: Orientation,
    /// Phones do not use sRGB: without it the colours come out dull.
    color_profile: Option<Vec<u8>>,
}

fn open(source: &Path) -> Result<Decoded, Failure> {
    from_reader(ImageReader::open(source)?)
}

fn decode(encoded: &[u8]) -> Result<Decoded, Failure> {
    from_reader(ImageReader::new(Cursor::new(encoded)))
}

fn from_reader<R: std::io::BufRead + std::io::Seek>(
    reader: ImageReader<R>,
) -> Result<Decoded, Failure> {
    // By content: files with the wrong extension are common.
    let mut reader = reader.with_guessed_format()?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_DECODED_BYTES);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(Failure::unreadable)?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let color_profile = decoder.icc_profile().ok().flatten();
    Ok(Decoded {
        pixels: DynamicImage::from_decoder(decoder).map_err(Failure::unreadable)?,
        orientation,
        color_profile,
    })
}

impl Decoded {
    fn encode(self, max_edge: Option<u32>, quality: u8) -> Result<Vec<u8>, Failure> {
        let mut pixels = match max_edge {
            Some(edge) if self.pixels.width().max(self.pixels.height()) > edge => {
                self.pixels.thumbnail(edge, edge)
            }
            _ => self.pixels,
        };
        pixels.apply_orientation(self.orientation);

        let mut jpeg = Vec::new();
        let mut encoder = JpegEncoder::new_with_quality(&mut jpeg, quality);
        if let Some(profile) = self.color_profile {
            let _ = encoder.set_icc_profile(profile);
        }
        let pixels = without_transparency(pixels);
        encoder
            .write_image(
                pixels.as_raw(),
                pixels.width(),
                pixels.height(),
                image::ExtendedColorType::Rgb8,
            )
            .map_err(Failure::unreadable)?;
        Ok(jpeg)
    }
}

/// JPEG has no transparency; dropping it would show whatever colour is hidden
/// under the transparent pixels.
fn without_transparency(pixels: DynamicImage) -> image::RgbImage {
    if !pixels.color().has_alpha() {
        return pixels.into_rgb8();
    }
    let pixels = pixels.into_rgba8();
    image::RgbImage::from_fn(pixels.width(), pixels.height(), |x, y| {
        let [r, g, b, alpha] = pixels.get_pixel(x, y).0;
        let over_white = |channel: u8| {
            let alpha = u16::from(alpha);
            ((u16::from(channel) * alpha + 255 * (255 - alpha)) / 255) as u8
        };
        image::Rgb([over_white(r), over_white(g), over_white(b)])
    })
}

fn video_frame(source: &Path, cancel: &AtomicBool) -> Result<Vec<u8>, Failure> {
    let filter = format!(
        "scale='min({THUMBNAIL_EDGE},iw)':'min({THUMBNAIL_EDGE},ih)':force_original_aspect_ratio=decrease"
    );
    let frame = |seek: &[&str]| {
        run_ffmpeg(Priority::Background, cancel, |command| {
            command
                .args(seek)
                .arg("-i")
                .arg(source)
                // Capital V: not the cover some files carry as a video track.
                .args(["-map", "0:V:0", "-vf", &filter, "-q:v", "4"]);
        })
    };
    // Past the black first instant, but on a keyframe: decoding up to an exact
    // time can take seconds.
    match frame(&["-noaccurate_seek", "-ss", "1"]) {
        // Shorter than that.
        Err(Failure::Unreadable(_)) => frame(&[]),
        result => result,
    }
}

fn photo_as_jpeg(
    source: &Path,
    priority: Priority,
    cancel: &AtomicBool,
) -> Result<Vec<u8>, Failure> {
    // Without a filter: ffmpeg refuses one while it joins tiles.
    let jpeg = run_ffmpeg(priority, cancel, |command| {
        command.arg("-i").arg(source).args(["-q:v", "2"]);
    })?;
    if let Some(expected) = heif::displayed_size(source) {
        let (width, height) = ImageReader::new(Cursor::new(&jpeg))
            .with_guessed_format()?
            .into_dimensions()
            .map_err(Failure::unreadable)?;
        // Chroma subsampling can round an odd side.
        if width.abs_diff(expected.0) > 2 || height.abs_diff(expected.1) > 2 {
            return Err(Failure::unreadable(format!(
                "This ffmpeg decodes {width}x{height} of a {}x{} photo.",
                expected.0, expected.1
            )));
        }
    }
    Ok(jpeg)
}

#[derive(Clone, Copy, PartialEq)]
enum Priority {
    /// Somebody is waiting for this one image.
    Normal,
    /// Must not slow down the video being played or a running job.
    Background,
}

/// Runs ffmpeg for one JPEG frame, which it returns.
fn run_ffmpeg(
    priority: Priority,
    cancel: &AtomicBool,
    configure: impl FnOnce(&mut Command),
) -> Result<Vec<u8>, Failure> {
    let program = find_binary("ffmpeg").map_err(|_| Failure::NoFfmpeg)?;
    let mut command = no_window_command(&program);
    command.args(["-v", "error", "-nostdin"]);
    if priority == Priority::Background {
        command.args(["-threads", "1", "-filter_threads", "1"]);
        lower_priority(&mut command);
    }
    configure(&mut command);
    command
        .args([
            "-frames:v",
            "1",
            "-f",
            "image2pipe",
            "-c:v",
            "mjpeg",
            "pipe:1",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = command.spawn()?;
    // Both pipes are read meanwhile: a full one would stop ffmpeg.
    let stdout = read_in_background(child.stdout.take());
    let stderr = read_in_background(child.stderr.take());
    let started = Instant::now();
    let stopped = loop {
        match child.try_wait() {
            Ok(Some(_)) => break None,
            Ok(None) if cancel.load(Ordering::Relaxed) => break Some(Failure::Cancelled),
            Ok(None) if started.elapsed() > FFMPEG_TIMEOUT => {
                break Some(Failure::unreadable("ffmpeg took too long."))
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(error) => break Some(error.into()),
        }
    };
    if stopped.is_some() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let image = stdout.join().unwrap_or_default();
    let errors = stderr.join().unwrap_or_default();
    match stopped {
        Some(failure) => Err(failure),
        // Seeking past the end is a success without a frame.
        None if image.is_empty() => {
            Err(Failure::unreadable(String::from_utf8_lossy(&errors).trim()))
        }
        None => Ok(image),
    }
}

fn read_in_background(
    pipe: Option<impl Read + Send + 'static>,
) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut content = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut content);
        }
        content
    })
}

fn lower_priority(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
        // Replaces the flags set before, so the first one is repeated.
        command.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    }
    #[cfg(not(windows))]
    let _ = command;
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage, Rgba, RgbaImage};
    use std::path::PathBuf;

    const RED: [u8; 3] = [255, 0, 0];
    const BLUE: [u8; 3] = [0, 0, 255];
    const WANTED: AtomicBool = AtomicBool::new(false);

    /// `size` split in two halves, the first one red: left and right, or
    /// above and below.
    fn halves(width: u32, height: u32) -> RgbImage {
        RgbImage::from_fn(width, height, |x, _| {
            Rgb(if x < width / 2 { RED } else { BLUE })
        })
    }

    /// A JPEG of `image` whose EXIF asks for `orientation`.
    fn jpeg(image: &RgbImage, orientation: u8) -> Vec<u8> {
        let mut encoded = Vec::new();
        let mut encoder = JpegEncoder::new_with_quality(&mut encoded, 95);
        let mut tiff = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec();
        tiff.extend([orientation, 0, 0, 0, 0, 0, 0, 0]);
        encoder.set_exif_metadata(tiff).unwrap();
        encoder.encode_image(image).unwrap();
        encoded
    }

    fn save(content: &[u8], name: &str) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        std::fs::write(&path, content).unwrap();
        (dir, path)
    }

    fn pixels(jpeg: &[u8]) -> RgbImage {
        image::load_from_memory(jpeg).unwrap().into_rgb8()
    }

    #[track_caller]
    fn assert_color(image: &RgbImage, x: u32, y: u32, expected: [u8; 3]) {
        let found = image.get_pixel(x, y).0;
        let close = found.iter().zip(expected).all(|(a, b)| a.abs_diff(b) < 40);
        assert!(close, "{found:?} at {x},{y} instead of {expected:?}");
    }

    fn ffmpeg(args: &[&str], output: &Path) -> bool {
        let Ok(program) = find_binary("ffmpeg") else {
            eprintln!("skipping: ffmpeg not installed");
            return false;
        };
        let status = no_window_command(&program)
            .args(["-v", "error", "-y"])
            .args(args)
            .arg(output)
            .status()
            .unwrap();
        assert!(status.success());
        true
    }

    #[test]
    fn a_photo_shrinks_and_keeps_its_shape() {
        let (_dir, path) = save(&jpeg(&halves(1600, 800), 1), "a.jpg");
        let thumbnail = pixels(&thumbnail(&path, &WANTED).unwrap());
        assert_eq!(thumbnail.dimensions(), (400, 200));
        assert_color(&thumbnail, 20, 100, RED);
        assert_color(&thumbnail, 380, 100, BLUE);
    }

    #[test]
    fn a_small_photo_is_not_enlarged() {
        let (_dir, path) = save(&jpeg(&halves(64, 32), 1), "a.jpg");
        let thumbnail = pixels(&thumbnail(&path, &WANTED).unwrap());
        assert_eq!(thumbnail.dimensions(), (64, 32));
    }

    /// Orientation 6: the camera was held upright, turn it to the right.
    #[test]
    fn a_photo_taken_upright_is_shown_upright() {
        let (_dir, path) = save(&jpeg(&halves(800, 400), 6), "a.jpg");
        let thumbnail = pixels(&thumbnail(&path, &WANTED).unwrap());
        assert_eq!(thumbnail.dimensions(), (200, 400));
        assert_color(&thumbnail, 100, 20, RED);
        assert_color(&thumbnail, 100, 380, BLUE);
    }

    #[test]
    fn transparent_pixels_become_white() {
        let mut png = Cursor::new(Vec::new());
        RgbaImage::from_pixel(50, 50, Rgba([0, 0, 0, 0]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let (_dir, path) = save(png.get_ref(), "a.png");
        let thumbnail = pixels(&thumbnail(&path, &WANTED).unwrap());
        assert_color(&thumbnail, 25, 25, [255; 3]);
    }

    #[test]
    fn a_file_that_is_not_an_image_is_unreadable() {
        for name in ["a.jpg", "a.heic", "a.mp4"] {
            let (_dir, path) = save(b"nothing to see", name);
            let failure = thumbnail(&path, &WANTED).unwrap_err();
            assert!(
                matches!(failure, Failure::Unreadable(_) | Failure::NoFfmpeg),
                "{name}: {failure:?}"
            );
        }
    }

    /// An ffmpeg too old to join tiles has to fail, never return one of them.
    #[test]
    fn a_heic_comes_out_whole_or_not_at_all() {
        let (_dir, path) = save(heif::TILED, "a.heic");
        match full_size(&path, &WANTED) {
            Ok(full) => {
                let full = pixels(&full);
                assert_eq!(full.dimensions(), (2048, 1400));
                assert_color(&full, 1024, 100, RED);
                assert_color(&full, 1024, 1300, BLUE);
                let small = pixels(&thumbnail(&path, &WANTED).unwrap());
                assert_eq!(small.dimensions(), (400, 273));
            }
            Err(failure) => eprintln!("not decoded: {failure:?}"),
        }
    }

    /// One turn to the left takes what was above to the left.
    #[test]
    fn a_heic_follows_the_rotation_in_the_file() {
        let (_dir, path) = save(&heif::tiled_and_rotated(1), "a.heic");
        match thumbnail(&path, &WANTED) {
            Ok(small) => {
                let small = pixels(&small);
                assert_eq!(small.dimensions(), (273, 400));
                assert_color(&small, 20, 200, RED);
                assert_color(&small, 250, 200, BLUE);
            }
            Err(failure) => eprintln!("not decoded: {failure:?}"),
        }
    }

    /// TIFF has more variants than the decoder in Rust knows, and phones and
    /// chats rename HEIC files to `.jpg`.
    #[test]
    fn what_the_quick_decoder_cannot_open_goes_through_ffmpeg() {
        let dir = tempfile::tempdir().unwrap();
        let tiff = dir.path().join("a.tif");
        let input = "color=red:size=800x600";
        let args = [
            "-f",
            "lavfi",
            "-i",
            input,
            "-frames:v",
            "1",
            "-pix_fmt",
            "yuv420p",
        ];
        if !ffmpeg(&args, &tiff) {
            return;
        }
        assert!(open(&tiff).is_err(), "no longer a case for ffmpeg");
        let small = pixels(&thumbnail(&tiff, &WANTED).unwrap());
        assert_eq!(small.dimensions(), (400, 300));
        assert_color(&small, 200, 150, RED);
        let full = pixels(&full_size(&tiff, &WANTED).unwrap());
        assert_eq!(full.dimensions(), (800, 600));
    }

    #[test]
    fn a_video_of_any_length_has_a_thumbnail() {
        let dir = tempfile::tempdir().unwrap();
        for seconds in ["0.4", "3"] {
            let path = dir.path().join(format!("{seconds}.mp4"));
            let input = format!("color=red:size=1280x720:rate=30:duration={seconds}");
            if !ffmpeg(&["-f", "lavfi", "-i", &input, "-pix_fmt", "yuv420p"], &path) {
                return;
            }
            let thumbnail = pixels(&thumbnail(&path, &WANTED).unwrap());
            assert_eq!(thumbnail.dimensions(), (400, 225));
            assert_color(&thumbnail, 200, 100, RED);
        }
    }

    #[test]
    fn a_rotated_video_is_shown_upright() {
        let dir = tempfile::tempdir().unwrap();
        let plain = dir.path().join("plain.mp4");
        let input = "color=red:size=640x360:rate=30:duration=2";
        if !ffmpeg(&["-f", "lavfi", "-i", input, "-pix_fmt", "yuv420p"], &plain) {
            return;
        }
        let rotated = dir.path().join("rotated.mp4");
        let plain = plain.to_string_lossy();
        ffmpeg(
            &["-display_rotation", "90", "-i", &plain, "-c", "copy"],
            &rotated,
        );
        let thumbnail = pixels(&thumbnail(&rotated, &WANTED).unwrap());
        assert_eq!(thumbnail.dimensions(), (225, 400));
    }

    #[test]
    fn a_cancelled_video_does_not_wait_for_ffmpeg() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.mp4");
        let input = "color=red:size=640x360:rate=30:duration=2";
        if !ffmpeg(&["-f", "lavfi", "-i", input], &path) {
            return;
        }
        let cancelled = AtomicBool::new(true);
        assert_eq!(thumbnail(&path, &cancelled), Err(Failure::Cancelled));
    }
}

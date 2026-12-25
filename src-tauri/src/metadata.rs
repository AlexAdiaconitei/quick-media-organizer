//! Carries EXIF across an image conversion.
//!
//! ffmpeg does not write EXIF when it encodes a still: a `.heic` converted to
//! `.jpg` comes out with no capture date and no GPS however `keep_metadata` is
//! set, because `-map_metadata` only moves container-level tags and the mjpeg
//! and libwebp encoders write none. So the block is read from the source
//! (`kamadak-exif` reads HEIF/JPEG/PNG/WebP/TIFF containers) and spliced into
//! the converted file (`img-parts` rewrites JPEG/PNG/WebP containers without
//! touching the pixels).
//!
//! A photo without readable EXIF, or whose target container cannot hold it, is
//! still a valid conversion. Once an EXIF block has been found, however, a
//! rewrite failure is reported so `keep_metadata` never succeeds deceptively.

use std::fs;
use std::io::{BufReader, Cursor, Read};
use std::path::Path;

use image::metadata::Orientation;
use image::{DynamicImage, ImageReader};
use img_parts::{Bytes, DynImage, ImageEXIF};

use crate::thumbnails::heif;

/// A segment holds 64 KB, with its length and the `Exif` mark.
const MAX_JPEG_EXIF: usize = 0xFFFF - 2 - 6;

/// Output formats whose container has somewhere to put an EXIF block.
///
/// AVIF is deliberately absent: it is ISOBMFF, which `img-parts` does not
/// rewrite. `is_metadata_preserved` reports that to the UI so the checkbox
/// cannot promise something this build does not do.
pub fn can_carry_exif(extension: &str) -> bool {
    matches!(extension, "jpg" | "jpeg" | "png" | "webp")
}

/// `img-parts` splices a JPEG's EXIF segment in at a fixed index and panics on
/// a file with fewer segments than that. Anything ffmpeg writes has far more
/// (quantisation tables, frame header, scan), but the input here is a file on
/// disk, so it is checked rather than assumed: a panic in a worker would take
/// the whole batch job down with it.
fn can_hold_a_segment(image: &DynImage) -> bool {
    match image {
        DynImage::Jpeg(jpeg) => jpeg.segments().len() >= 3,
        _ => true,
    }
}

/// The TIFF block holding the source's EXIF, whatever container it came in.
fn read_exif_blob(source: &Path) -> Option<Vec<u8>> {
    let file = fs::File::open(source).ok()?;
    let exif = exif::Reader::new()
        .read_from_container(&mut BufReader::new(file))
        .ok()?;
    let mut start = [0; 4];
    fs::File::open(source).ok()?.read_exact(&mut start).ok()?;
    if matches!(&start, b"II*\0" | b"MM\0*") {
        return details_of_tiff(&exif);
    }
    let blob = exif.buf();
    (!blob.is_empty()).then(|| blob.to_vec())
}

/// A TIFF is itself an EXIF block, pixels included. This is one without them,
/// nor what only describes how they are stored.
fn details_of_tiff(exif: &exif::Exif) -> Option<Vec<u8>> {
    use exif::{Context, In, Tag};
    let kept = |tag: Tag| match tag.context() {
        Context::Tiff => matches!(
            tag,
            Tag::ImageDescription
                | Tag::Make
                | Tag::Model
                | Tag::Orientation
                | Tag::XResolution
                | Tag::YResolution
                | Tag::ResolutionUnit
                | Tag::Software
                | Tag::DateTime
                | Tag::Artist
                | Tag::Copyright
        ),
        // Its offsets only work in the original file.
        _ => tag != Tag::MakerNote,
    };
    let mut writer = exif::experimental::Writer::new();
    exif.fields()
        .filter(|field| field.ifd_num == In::PRIMARY && kept(field.tag))
        .for_each(|field| writer.push_field(field));
    let mut blob = Cursor::new(Vec::new());
    writer.write(&mut blob, exif.little_endian()).ok()?;
    Some(blob.into_inner())
}

/// Copies the source's EXIF onto `target`, in place.
///
/// Returns whether anything was written. Errors are only returned for a target
/// that could not be rewritten after its metadata was resolved; a missing or
/// unreadable source block is simply "nothing to copy".
pub fn copy_exif(source: &Path, target: &Path) -> Result<bool, String> {
    let extension = target
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !can_carry_exif(&extension) {
        return Ok(false);
    }

    let Some(mut blob) = read_exif_blob(source) else {
        return Ok(false);
    };

    let encoded = fs::read(target).map_err(|e| format!("Cannot read the converted file: {e}"))?;
    let Some(mut image) = DynImage::from_bytes(Bytes::from(encoded))
        .map_err(|e| format!("Cannot parse the converted file: {e}"))?
    else {
        return Ok(false);
    };

    // Never overwrite what the encoder itself produced.
    if image.exif().is_some() {
        return Ok(false);
    }
    if !can_hold_a_segment(&image) {
        return Ok(false);
    }
    // `img-parts` panics on more, which would stop the whole batch.
    if matches!(image, DynImage::Jpeg(_)) && blob.len() > MAX_JPEG_EXIF {
        return Err("The metadata is too large for a JPEG.".into());
    }
    describe_converted(&mut blob, source, target);
    image.set_exif(Some(Bytes::from(blob)));

    // Written beside the target and renamed over it, so a failure half way
    // through cannot leave a truncated image where a valid one was.
    let staged = target.with_extension(format!("{extension}.qmo-exif"));
    let file =
        fs::File::create(&staged).map_err(|e| format!("Cannot write the converted file: {e}"))?;
    if let Err(error) = image.encoder().write_to(file) {
        let _ = fs::remove_file(&staged);
        return Err(format!("Cannot write the converted file: {error}"));
    }
    fs::rename(&staged, target).map_err(|e| {
        let _ = fs::remove_file(&staged);
        format!("Cannot replace the converted file: {e}")
    })?;

    Ok(true)
}

const ORIENTATION: u16 = 0x0112;
const IMAGE_WIDTH: u16 = 0x0100;
const IMAGE_LENGTH: u16 = 0x0101;
const EXIF_IFD: u16 = 0x8769;
const PIXEL_X_DIMENSION: u16 = 0xA002;
const PIXEL_Y_DIMENSION: u16 = 0xA003;

/// Corrects what the block says about the pixels, which are no longer those of
/// the original. ffmpeg turns them as `Orientation` asks, and a viewer that
/// still found it there would turn them a second time.
///
/// Everything is overwritten where it is: moving data would break the offsets
/// inside the notes of the camera maker.
fn describe_converted(blob: &mut [u8], source: &Path, target: &Path) {
    let Some(mut tiff) = Tiff::new(blob) else {
        return;
    };
    let Some(main) = tiff.first_ifd() else {
        return;
    };
    let orientation = tiff
        .entry(main, ORIENTATION)
        .and_then(|entry| tiff.u16(entry + 8))
        .and_then(|value| Orientation::from_exif(value.try_into().ok()?))
        .unwrap_or(Orientation::NoTransforms);
    let turned = heif::is_heif(source)
        || (orientation != Orientation::NoTransforms && was_turned(source, target, orientation));

    if let Some((width, height)) = size_of(target) {
        for (tag, value) in [(IMAGE_WIDTH, width), (IMAGE_LENGTH, height)] {
            tiff.set(main, tag, value);
        }
        let details = tiff
            .entry(main, EXIF_IFD)
            .and_then(|entry| tiff.u32(entry + 8));
        if let Some(details) = details {
            tiff.set(details as usize, PIXEL_X_DIMENSION, width);
            tiff.set(details as usize, PIXEL_Y_DIMENSION, height);
        }
    }
    if turned {
        tiff.set(main, ORIENTATION, 1);
        // The embedded thumbnail still has the pixels as the camera stored
        // them. Without it, viewers make their own.
        tiff.end_chain(main);
    }
}

fn size_of(path: &Path) -> Option<(u32, u32)> {
    ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()
}

/// Whether the converted pixels are the stored ones already turned. It depends
/// on the format and on the version of ffmpeg, so it is looked at.
fn was_turned(source: &Path, target: &Path, orientation: Orientation) -> bool {
    let quarter_turn = matches!(
        orientation,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    );
    if let (true, Some(stored), Some(converted)) = (quarter_turn, size_of(source), size_of(target))
    {
        let wide = |(width, height): (u32, u32)| width.cmp(&height);
        if wide(stored).is_ne() && wide(converted).is_ne() {
            return wide(stored) != wide(converted);
        }
    }

    let small = |path: &Path| {
        let image = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
        Some(image.decode().ok()?.thumbnail_exact(32, 32))
    };
    let (Some(stored), Some(converted)) = (small(source), small(target)) else {
        // A current ffmpeg turns every format that has an orientation.
        return true;
    };
    let mut expected = stored.clone();
    expected.apply_orientation(orientation);
    difference(&expected, &converted) <= difference(&stored, &converted)
}

fn difference(a: &DynamicImage, b: &DynamicImage) -> u64 {
    let (a, b) = (a.to_rgb8(), b.to_rgb8());
    a.iter()
        .zip(b.iter())
        .map(|(a, b)| u64::from(a.abs_diff(*b)))
        .sum()
}

/// The structure of an EXIF block. Positions come from the file, so none is
/// trusted.
struct Tiff<'a> {
    data: &'a mut [u8],
    little_endian: bool,
}

impl<'a> Tiff<'a> {
    fn new(data: &'a mut [u8]) -> Option<Self> {
        let little_endian = match data.get(..4)? {
            b"II*\0" => true,
            b"MM\0*" => false,
            _ => return None,
        };
        Some(Self {
            data,
            little_endian,
        })
    }

    fn u16(&self, at: usize) -> Option<u16> {
        let bytes = self.data.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if self.little_endian {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        })
    }

    fn u32(&self, at: usize) -> Option<u32> {
        let bytes = self.data.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if self.little_endian {
            u32::from_le_bytes(bytes)
        } else {
            u32::from_be_bytes(bytes)
        })
    }

    fn first_ifd(&self) -> Option<usize> {
        self.u32(4).map(|at| at as usize)
    }

    /// Position of the 12 bytes of `tag`: tag, type, count and value.
    fn entry(&self, ifd: usize, tag: u16) -> Option<usize> {
        (0..usize::from(self.u16(ifd)?))
            .map(|index| ifd + 2 + index * 12)
            .find(|entry| self.u16(*entry) == Some(tag))
    }

    /// Changes a number that is already there.
    fn set(&mut self, ifd: usize, tag: u16, value: u32) {
        const SHORT: u16 = 3;
        const LONG: u16 = 4;
        let Some(entry) = self.entry(ifd, tag) else {
            return;
        };
        let short = u16::try_from(value).ok().filter(|_| tag == ORIENTATION);
        let (kind, value) = match short {
            // The first two bytes of the four, in either byte order.
            Some(value) if self.little_endian => (SHORT, u32::from(value)),
            Some(value) => (SHORT, u32::from(value) << 16),
            None => (LONG, value),
        };
        self.write(entry + 2, &kind.to_be_bytes());
        self.write(entry + 4, &1u32.to_be_bytes());
        self.write(entry + 8, &value.to_be_bytes());
    }

    /// Leaves `ifd` as the last one.
    fn end_chain(&mut self, ifd: usize) {
        if let Some(entries) = self.u16(ifd) {
            self.write(ifd + 2 + usize::from(entries) * 12, &[0; 4]);
        }
    }

    fn write(&mut self, at: usize, big_endian: &[u8]) {
        let Some(place) = self.data.get_mut(at..at + big_endian.len()) else {
            return;
        };
        place.copy_from_slice(big_endian);
        if self.little_endian {
            place.reverse();
        }
    }
}

/// Photos of four coloured quarters with a complete EXIF block.
#[cfg(test)]
pub mod fixtures {
    use super::*;
    use image::{ImageDecoder, Rgb, RgbImage};

    const QUARTERS: [[u8; 3]; 4] = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 255]];

    /// A 400x240 photo with the pixels stored as a camera held in the position
    /// `held` stores them, and `tag` as its orientation.
    pub fn write_photo(path: &Path, held: u8, tag: u8) {
        let mut pixels = DynamicImage::ImageRgb8(RgbImage::from_fn(400, 240, |x, y| {
            Rgb(QUARTERS[usize::from(x >= 200) + 2 * usize::from(y >= 120)])
        }));
        // The opposite of what a viewer does: only the quarter turns differ.
        let stored = match held {
            6 => 8,
            8 => 6,
            other => other,
        };
        pixels.apply_orientation(Orientation::from_exif(stored).unwrap());
        pixels.save(path).unwrap();
        let mut file = DynImage::from_bytes(fs::read(path).unwrap().into())
            .unwrap()
            .unwrap();
        file.set_exif(Some(
            exif_block(tag, pixels.width(), pixels.height()).into(),
        ));
        file.encoder()
            .write_to(fs::File::create(path).unwrap())
            .unwrap();
    }

    /// Make, orientation, pixel size and an embedded thumbnail.
    fn exif_block(orientation: u8, width: u32, height: u32) -> Vec<u8> {
        let mut out = b"II*\0\x08\0\0\0".to_vec();
        let mut ifd = |entries: &[(u16, u16, u32, u32)], next: u32| {
            out.extend((entries.len() as u16).to_le_bytes());
            for (tag, kind, count, value) in entries {
                out.extend(tag.to_le_bytes());
                out.extend(kind.to_le_bytes());
                out.extend(count.to_le_bytes());
                out.extend(value.to_le_bytes());
            }
            out.extend(next.to_le_bytes());
        };
        let make = u32::from_le_bytes(*b"QMO\0");
        ifd(
            &[
                (0x010F, 2, 4, make),
                (0x0112, 3, 1, orientation.into()),
                (0x8769, 4, 1, 50),
            ],
            80,
        );
        // Cameras write these as 16 or as 32 bits.
        ifd(&[(0xA002, 3, 1, width), (0xA003, 4, 1, height)], 0);
        ifd(&[(0x0201, 4, 1, 110), (0x0202, 4, 1, 4)], 0);
        out.extend([0xFF, 0xD8, 0xFF, 0xD9]);
        out
    }

    /// The photo of [`write_photo`] as an uncompressed TIFF, over 64 KB.
    pub fn write_tiff(path: &Path, orientation: u8) {
        let photo = path.with_extension("png");
        write_photo(&photo, orientation, 1);
        let pixels = image::open(&photo).unwrap().into_rgb8();
        fs::remove_file(photo).unwrap();
        let (width, height) = pixels.dimensions();
        let after = 8 + 2 + 11 * 12 + 4;
        let mut out = b"II*\0\x08\0\0\0\x0B\0".to_vec();
        for (tag, kind, count, value) in [
            (0x0100u16, 4u16, 1u32, width),
            (0x0101, 4, 1, height),
            (0x0102, 3, 3, after),
            (0x0103, 3, 1, 1),
            (0x0106, 3, 1, 2),
            (0x010F, 2, 4, u32::from_le_bytes(*b"QMO\0")),
            (0x0111, 4, 1, after + 6),
            (0x0112, 3, 1, orientation.into()),
            (0x0115, 3, 1, 3),
            (0x0116, 4, 1, height),
            (0x0117, 4, 1, width * height * 3),
        ] {
            out.extend(tag.to_le_bytes());
            out.extend(kind.to_le_bytes());
            out.extend(count.to_le_bytes());
            out.extend(value.to_le_bytes());
        }
        out.extend([0, 0, 0, 0, 8, 0, 8, 0, 8, 0]);
        out.extend(pixels.as_raw());
        fs::write(path, out).unwrap();
    }

    pub struct ReadExif {
        pub orientation: Option<u32>,
        pub pixel_size: Option<(u32, u32)>,
        pub make: Option<String>,
        pub has_thumbnail: bool,
    }

    pub fn read_exif(path: &Path) -> ReadExif {
        use exif::{In, Tag};
        let exif = exif::Reader::new()
            .read_from_container(&mut BufReader::new(fs::File::open(path).unwrap()))
            .unwrap();
        let number = |tag| exif.get_field(tag, In::PRIMARY)?.value.get_uint(0);
        ReadExif {
            orientation: number(Tag::Orientation),
            pixel_size: number(Tag::PixelXDimension).zip(number(Tag::PixelYDimension)),
            make: exif
                .get_field(Tag::Make, In::PRIMARY)
                .map(|field| field.display_value().to_string().replace('"', "")),
            has_thumbnail: exif
                .get_field(Tag::JPEGInterchangeFormat, In::THUMBNAIL)
                .is_some(),
        }
    }

    /// As a viewer shows it: pixels plus the orientation of the file.
    pub fn assert_upright(path: &Path, case: &str) {
        let mut decoder = ImageReader::open(path).unwrap().into_decoder().unwrap();
        let orientation = decoder.orientation().unwrap();
        let mut seen = DynamicImage::from_decoder(decoder).unwrap();
        seen.apply_orientation(orientation);
        let seen = seen.into_rgb8();
        let (width, height) = seen.dimensions();
        assert!(width > height, "{case}: seen as {width}x{height}");
        for (index, expected) in QUARTERS.iter().enumerate() {
            let x = if index % 2 == 0 { 20 } else { width - 20 };
            let y = if index < 2 { 20 } else { height - 20 };
            let found = seen.get_pixel(x, y);
            let close = found
                .0
                .iter()
                .zip(expected)
                .all(|(a, b)| a.abs_diff(*b) < 60);
            assert!(close, "{case}: quarter {index} is {found:?}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_containers_that_can_hold_exif_are_offered() {
        assert!(can_carry_exif("jpg"));
        assert!(can_carry_exif("webp"));
        assert!(can_carry_exif("png"));
        // ISOBMFF: img-parts cannot rewrite these, so the UI must not claim it.
        assert!(!can_carry_exif("avif"));
        assert!(!can_carry_exif("gif"));
    }

    /// The whole point of the module: a JPEG that ffmpeg wrote without EXIF
    /// comes back out with the source's block attached.
    #[test]
    fn exif_is_spliced_into_a_jpeg_that_had_none() {
        let dir = tempfile::tempdir().expect("temp dir");

        let source = dir.path().join("source.jpg");
        fs::write(&source, jpeg_with_exif()).expect("write source");
        let target = dir.path().join("converted.jpg");
        fs::write(&target, jpeg_without_exif()).expect("write target");

        assert!(copy_exif(&source, &target).expect("copy"));

        let carried = read_exif_blob(&target).expect("the converted file now has EXIF");
        assert_eq!(carried, read_exif_blob(&source).expect("source EXIF"));
    }

    #[test]
    fn a_source_without_exif_leaves_the_target_alone() {
        let dir = tempfile::tempdir().expect("temp dir");

        let source = dir.path().join("source.jpg");
        fs::write(&source, jpeg_without_exif()).expect("write source");
        let target = dir.path().join("converted.jpg");
        fs::write(&target, jpeg_without_exif()).expect("write target");

        assert!(!copy_exif(&source, &target).expect("copy"));
        assert_eq!(fs::read(&target).unwrap(), jpeg_without_exif());
    }

    /// An ffmpeg that leaves the pixels alone needs the viewer to turn them.
    #[test]
    fn the_orientation_stays_when_the_pixels_were_not_turned() {
        let dir = tempfile::tempdir().expect("temp dir");
        for orientation in 2..=8 {
            let source = dir.path().join("source.jpg");
            fixtures::write_photo(&source, orientation, orientation);
            let target = dir.path().join("converted.jpg");
            image::open(&source).unwrap().save(&target).unwrap();

            assert!(copy_exif(&source, &target).expect("copy"));

            fixtures::assert_upright(&target, &format!("orientation {orientation}"));
            let exif = fixtures::read_exif(&target);
            assert_eq!(exif.orientation, Some(orientation.into()));
            assert!(exif.has_thumbnail);
        }
    }

    #[test]
    fn a_big_endian_block_is_corrected_too() {
        let mut blob =
            b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\x09".to_vec();
        let mut tiff = Tiff::new(&mut blob).unwrap();
        tiff.set(8, ORIENTATION, 1);
        tiff.end_chain(8);
        assert_eq!(
            blob,
            b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x01\0\0\0\0\0\0"
        );
    }

    #[test]
    fn a_damaged_block_does_not_panic() {
        let dir = tempfile::tempdir().expect("temp dir");
        let photo = dir.path().join("photo.jpg");
        fixtures::write_photo(&photo, 6, 6);
        let whole = read_exif_blob(&photo).unwrap();
        for length in 0..whole.len() {
            describe_converted(&mut whole[..length].to_vec(), &photo, &photo);
        }
        for at in 4..whole.len() {
            let mut damaged = whole.clone();
            damaged[at] = 0xFF;
            describe_converted(&mut damaged, &photo, &photo);
        }
    }

    /// A JPEG shaped like something an encoder emits: SOI, JFIF, then the
    /// quantisation/frame/scan segments. The pixels are irrelevant, but the
    /// segment *count* is not — `img-parts` inserts EXIF at a fixed index.
    fn jpeg_without_exif() -> Vec<u8> {
        let mut out = vec![0xFF, 0xD8];

        // APP0/JFIF, so the file is recognisably a JPEG to every parser.
        out.extend_from_slice(&[0xFF, 0xE0, 0x00, 0x10]);
        out.extend_from_slice(b"JFIF\0");
        out.extend_from_slice(&[0x01, 0x01, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00]);

        // COM x3: stand-ins for DQT/SOF/DHT. Same effect on the segment list,
        // without hand-writing Huffman tables.
        for note in [b"one", b"two", b"tre"] {
            out.extend_from_slice(&[0xFF, 0xFE, 0x00, 0x05]);
            out.extend_from_slice(note);
        }

        out.extend_from_slice(&[0xFF, 0xD9]);
        out
    }

    /// The same file with an APP1 segment holding a little-endian TIFF header
    /// and one IFD entry (Orientation = 1).
    fn jpeg_with_exif() -> Vec<u8> {
        let tiff = tiff_block();
        let payload_len = (b"Exif\0\0".len() + tiff.len() + 2) as u16;

        let mut out = vec![0xFF, 0xD8];
        out.extend_from_slice(&[0xFF, 0xE1]);
        out.extend_from_slice(&payload_len.to_be_bytes());
        out.extend_from_slice(b"Exif\0\0");
        out.extend_from_slice(&tiff);
        out.extend_from_slice(&[0xFF, 0xD9]);
        out
    }

    fn tiff_block() -> Vec<u8> {
        let mut tiff = Vec::new();
        tiff.extend_from_slice(b"II*\0"); // little endian, magic 42
        tiff.extend_from_slice(&8u32.to_le_bytes()); // offset of IFD0
        tiff.extend_from_slice(&1u16.to_le_bytes()); // one entry
        tiff.extend_from_slice(&0x0112u16.to_le_bytes()); // Orientation
        tiff.extend_from_slice(&3u16.to_le_bytes()); // SHORT
        tiff.extend_from_slice(&1u32.to_le_bytes()); // count
        tiff.extend_from_slice(&1u16.to_le_bytes()); // value: normal
        tiff.extend_from_slice(&0u16.to_le_bytes()); // padding to 4 bytes
        tiff.extend_from_slice(&0u32.to_le_bytes()); // no next IFD
        tiff
    }
}

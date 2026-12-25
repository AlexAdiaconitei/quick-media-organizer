//! Just enough HEIF to know how large a photo has to come out.
//!
//! Phones store a HEIC as dozens of tiles. An ffmpeg that does not know how to
//! join them decodes a single one without complaining, and a corner of the
//! photo must not pass for the photo.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// The boxes of a phone photo take a few KB; this only stops nonsense.
const MAX_META_BYTES: u64 = 4 * 1024 * 1024;

/// By content: phones and chats rename these files to `.jpg`.
pub fn is_heif(path: &Path) -> bool {
    let mut start = [0; 8];
    File::open(path)
        .and_then(|mut file| file.read_exact(&mut start))
        .is_ok_and(|()| &start[4..] == b"ftyp")
}

/// Width and height as shown, after the rotation stored in the file. `None`
/// when the file does not say, or crops the image in a way not handled here.
pub fn displayed_size(path: &Path) -> Option<(u32, u32)> {
    let meta = read_meta(&mut File::open(path).ok()?)?;
    let meta = meta.get(4..)?; // Version and flags.
    let primary = primary_item(find(meta, b"pitm")?)?;
    let iprp = find(meta, b"iprp")?;
    let properties: Vec<_> = boxes(find(iprp, b"ipco")?).collect();

    let mut size = None;
    let mut turned = false;
    for index in associations(find(iprp, b"ipma")?, primary)? {
        let Some((kind, body)) = index.checked_sub(1).and_then(|index| properties.get(index))
        else {
            continue;
        };
        match *kind {
            b"ispe" => size = Some((be32(body, 4)?, be32(body, 8)?)),
            b"irot" => turned = body.first()? % 2 == 1,
            b"clap" => return None,
            _ => {}
        }
    }
    size.map(|(width, height)| {
        if turned {
            (height, width)
        } else {
            (width, height)
        }
    })
}

/// Refuses a conversion of `source` that is not the whole photo. `max_edge` is
/// the limit the conversion was given for the longest side.
///
/// Files that are not HEIF, or do not say their size, are not judged.
pub fn check_whole(
    source: &Path,
    converted: (u32, u32),
    max_edge: Option<u32>,
) -> Result<(), String> {
    let Some((width, height)) = displayed_size(source) else {
        return Ok(());
    };
    let longest = width.max(height);
    let scale = max_edge.map_or(1.0, |edge| (f64::from(edge) / f64::from(longest)).min(1.0));
    // Resizing rounds to an even side, and chroma subsampling an odd one.
    let close =
        |side: u32, converted: u32| (f64::from(side) * scale - f64::from(converted)).abs() <= 2.0;
    if close(width, converted.0) && close(height, converted.1) {
        return Ok(());
    }
    Err(format!(
        "This version of FFmpeg only decoded a part of the photo ({}x{} of {width}x{height}). Update FFmpeg to convert it.",
        converted.0, converted.1
    ))
}

fn read_meta(file: &mut File) -> Option<Vec<u8>> {
    loop {
        let mut header = [0; 8];
        file.read_exact(&mut header).ok()?;
        // Sizes 0 (to the end) and 1 (64 bits) are only used for the pixels,
        // which come after the boxes this looks for.
        let body = u64::from(be32(&header, 0)?).checked_sub(8)?;
        if &header[4..] == b"meta" {
            let mut meta = Vec::new();
            file.take(body.min(MAX_META_BYTES))
                .read_to_end(&mut meta)
                .ok()?;
            return Some(meta);
        }
        file.seek(SeekFrom::Current(i64::try_from(body).ok()?))
            .ok()?;
    }
}

fn boxes(mut data: &[u8]) -> impl Iterator<Item = (&[u8; 4], &[u8])> {
    std::iter::from_fn(move || {
        let size = be32(data, 0)? as usize;
        let kind = data.get(4..8)?.try_into().ok()?;
        let body = data.get(8..size)?;
        data = &data[size..];
        Some((kind, body))
    })
}

fn find<'a>(data: &'a [u8], wanted: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(data)
        .find(|(kind, _)| *kind == wanted)
        .map(|(_, body)| body)
}

fn primary_item(pitm: &[u8]) -> Option<u32> {
    if *pitm.first()? == 0 {
        be16(pitm, 4).map(u32::from)
    } else {
        be32(pitm, 4)
    }
}

/// Positions, counted from 1, of the properties of `item`.
fn associations(ipma: &[u8], item: u32) -> Option<Vec<usize>> {
    let long_ids = *ipma.first()? >= 1;
    let long_indexes = ipma.get(3)? & 1 == 1;
    let mut at = 8;
    for _ in 0..be32(ipma, 4)? {
        let id = if long_ids {
            be32(ipma, at)?
        } else {
            be16(ipma, at)?.into()
        };
        at += if long_ids { 4 } else { 2 };
        let count = usize::from(*ipma.get(at)?);
        at += 1;
        let width = if long_indexes { 2 } else { 1 };
        let entries = ipma.get(at..at + count * width)?;
        at += count * width;
        if id == item {
            // The top bit says whether the property is essential.
            return Some(if long_indexes {
                entries
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| usize::from(u16::from_be_bytes(*pair) & 0x7FFF))
                    .collect()
            } else {
                entries
                    .iter()
                    .map(|entry| usize::from(entry & 0x7F))
                    .collect()
            });
        }
    }
    None
}

fn be16(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn be32(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

/// A 2048x1400 photo in 12 tiles, red above and blue below, written by the
/// encoder that comes with Windows from a generated image.
#[cfg(test)]
pub const TILED: &[u8] = include_bytes!("fixtures/tiled.heic");

/// [`TILED`] with `quarter_turns` to the left stored in it. No tool at hand
/// writes them, so the `pixi` property is overwritten with an `irot`, and the
/// tiles are left without it: only the whole photo is rotated.
#[cfg(test)]
pub fn tiled_and_rotated(quarter_turns: u8) -> Vec<u8> {
    let position = |name: &[u8]| {
        TILED
            .windows(4)
            .position(|window| window == name)
            .expect("a box of the fixture")
    };
    let mut file = TILED.to_vec();
    let pixi = position(b"pixi");
    file[pixi..pixi + 4].copy_from_slice(b"irot");
    file[pixi + 4] = quarter_turns;
    // Each tile: id (2), count (1), then ispe, hvcC and pixi.
    let first_tile = position(b"ipma") + 12;
    for tile in 0..12 {
        let pixi_of_tile = first_tile + tile * 6 + 5;
        assert_eq!(file[pixi_of_tile], 3);
        file[pixi_of_tile] = 1;
    }
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size_of(content: &[u8]) -> Option<(u32, u32)> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.heic");
        std::fs::write(&path, content).unwrap();
        displayed_size(&path)
    }

    #[test]
    fn a_tiled_photo_has_the_size_of_the_whole() {
        assert_eq!(size_of(TILED), Some((2048, 1400)));
    }

    #[test]
    fn a_quarter_turn_swaps_the_sides() {
        assert_eq!(size_of(&tiled_and_rotated(1)), Some((1400, 2048)));
        assert_eq!(size_of(&tiled_and_rotated(2)), Some((2048, 1400)));
    }

    #[test]
    fn only_the_whole_photo_is_accepted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.heic");
        std::fs::write(&path, tiled_and_rotated(1)).unwrap(); // 1400x2048
        let check = |converted, max_edge| check_whole(&path, converted, max_edge).is_ok();

        assert!(check((1400, 2048), None));
        assert!(check((1400, 2048), Some(4000)), "never enlarged");
        assert!(check((684, 1000), Some(1000)));
        assert!(check((682, 1000), Some(1000)), "rounded the other way");

        assert!(!check((512, 512), None), "one tile");
        assert!(!check((512, 512), Some(1000)), "one tile");
        assert!(!check((2048, 1400), None), "not turned");
        assert!(!check((1000, 684), Some(1000)), "not turned");

        std::fs::write(&path, b"not a HEIC").unwrap();
        assert!(check((512, 512), None));
    }

    #[test]
    fn a_damaged_file_has_no_size() {
        assert_eq!(size_of(b""), None);
        assert_eq!(size_of(&TILED[..700]), None);
        assert_eq!(size_of(&[0; 4096]), None);
    }
}

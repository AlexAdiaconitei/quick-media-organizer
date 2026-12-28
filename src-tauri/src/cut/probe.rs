//! What ffprobe knows about a video.

use super::MediaProbe;
use crate::video::FfmpegTools;
use serde_json::Value;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackKind {
    Video,
    Audio,
    Subtitle,
    /// Data, attachments, covers.
    Other,
}

#[derive(Debug, Clone)]
pub struct Track {
    pub index: usize,
    pub kind: TrackKind,
    /// Empty when ffmpeg does not know it.
    pub codec: String,
    /// Seconds in the file's own clock.
    pub start: Option<f64>,
    /// When its last frame ends, in that same clock.
    pub end: Option<f64>,
    pub has_b_frames: bool,
}

/// A probed video. Times handed to the rest of the module count from the
/// first instant of the file, as players show them; `start` is that instant in
/// the file's own clock, which is rarely zero in camera streams.
#[derive(Debug, Clone)]
pub struct SourceInfo {
    pub extension: String,
    pub start: f64,
    pub duration: f64,
    pub video: Track,
    pub tracks: Vec<Track>,
    /// Phones keep the place, camera and capture date in tags of their own.
    pub has_phone_tags: bool,
    /// The creation date when the file has it twice, as ffmpeg leaves it next
    /// to those tags. It reads `one;other` and then cannot write that.
    pub repeated_creation: Option<String>,
    pub media: MediaProbe,
}

impl SourceInfo {
    pub fn read(tools: &FfmpegTools, path: &Path) -> Result<Self, String> {
        let args = ["-show_format", "-show_streams", "-of", "json"].map(String::from);
        let text = tools.ffprobe(&args, path)?;
        let json: Value = serde_json::from_str(&text).map_err(|error| error.to_string())?;
        let size = fs::metadata(path).map_err(|error| error.to_string())?.len();
        let extension = crate::batch::ffmpeg_args::lower_extension(path);
        let mut info = Self::parse(&json, extension, size)?;
        let format = json["format"]["format_name"].as_str();
        if format.is_some_and(|name| name.contains("matroska")) {
            info.measure_sound_starts(tools, path)?;
        }
        Ok(info)
    }

    /// Matroska does not say when a track starts, and ffprobe answers 0 for
    /// sound that comes in later.
    fn measure_sound_starts(&mut self, tools: &FfmpegTools, path: &Path) -> Result<(), String> {
        let first_packets = |args: &[&str]| -> Result<Vec<(usize, f64)>, String> {
            let entries = ["-show_entries", "packet=stream_index,pts_time"];
            let args: Vec<String> = [args, &entries, &["-of", "csv=p=0"]]
                .concat()
                .into_iter()
                .map(String::from)
                .collect();
            let packets = tools.ffprobe(&args, path)?;
            let parse = |line: &str| {
                let mut fields = line.trim().split(',');
                Some((fields.next()?.parse().ok()?, fields.next()?.parse().ok()?))
            };
            Ok(packets.lines().filter_map(parse).collect())
        };
        if !self.tracks.iter().any(|t| t.kind == TrackKind::Audio) {
            return Ok(());
        }
        // Nearly always enough, and quick.
        let beginning = first_packets(&["-read_intervals", "%+1"])?;
        for track in &mut self.tracks {
            if track.kind != TrackKind::Audio {
                continue;
            }
            let is_first = |packets: &[(usize, f64)]| {
                let mut of_track = packets.iter().filter(|(index, _)| *index == track.index);
                of_track.next().map(|(_, time)| *time)
            };
            track.start = match is_first(&beginning) {
                Some(time) => Some(time),
                None => {
                    let index = track.index.to_string();
                    let interval = ["-select_streams", &index, "-read_intervals", "%+#1"];
                    is_first(&first_packets(&interval)?)
                }
            };
            if track.start.is_none() {
                // Empty.
                track.end = Some(self.start);
            }
        }
        Ok(())
    }

    fn parse(json: &Value, extension: String, size_bytes: u64) -> Result<Self, String> {
        let format = &json["format"];
        let streams = json["streams"].as_array().map_or(&[][..], Vec::as_slice);
        let tracks: Vec<Track> = streams.iter().map(parse_track).collect();
        let video = tracks
            .iter()
            .find(|track| track.kind == TrackKind::Video)
            .cloned()
            .ok_or("The file has no video track.")?;
        let raw = streams
            .iter()
            .find(|stream| stream["index"].as_u64() == Some(video.index as u64))
            .unwrap_or(&Value::Null);
        let start = seconds(&format["start_time"]).unwrap_or(0.0);
        let duration = seconds(&format["duration"])
            .or(video.end.map(|end| end - start))
            .ok_or("Could not read the video duration.")?;

        let tag = |name: &str| {
            [&format["tags"], &raw["tags"]]
                .into_iter()
                .find_map(|tags| tags[name].as_str())
                .map(str::to_string)
        };
        let written = tag("creation_time").unwrap_or_default();
        let creation = written.split(';').next().filter(|date| !date.is_empty());
        let creation = creation.map(str::to_string);
        let media = MediaProbe {
            duration_ms: to_ms(duration),
            width: raw["width"].as_u64().unwrap_or(0) as u32,
            height: raw["height"].as_u64().unwrap_or(0) as u32,
            fps: ratio(&raw["avg_frame_rate"])
                .or_else(|| ratio(&raw["r_frame_rate"]))
                .unwrap_or(0.0),
            video_codec: video.codec.clone(),
            audio_codec: tracks
                .iter()
                .find(|track| track.kind == TrackKind::Audio)
                .map(|track| track.codec.clone()),
            audio_bit_rate: streams
                .iter()
                .filter(|stream| stream["codec_type"] == "audio")
                .map(|stream| stream["bit_rate"].as_str()?.parse::<u64>().ok())
                .sum(),
            rotation: rotation(raw),
            size_bytes,
            captured_at: tag("com.apple.quicktime.creationdate").or_else(|| creation.clone()),
        };
        Ok(Self {
            extension,
            start,
            duration,
            video,
            has_phone_tags: format["tags"].as_object().is_some_and(|tags| {
                tags.keys()
                    .any(|key| key.starts_with("com.apple.") || key.starts_with("com.android."))
            }),
            repeated_creation: creation.filter(|date| *date != written),
            tracks,
            media,
        })
    }

    pub fn has_audio(&self) -> bool {
        let is_audio = |track: &Track| track.kind == TrackKind::Audio;
        self.tracks.iter().any(is_audio)
    }

    /// Start of the last keyframe at or before `at`, or 0 when there is none:
    /// a cut can then only begin where the file does.
    ///
    /// Only the surroundings of `at` are read. Indexed files jump straight to
    /// the keyframe; transport streams land anywhere, hence the wider retries.
    pub fn keyframe_before(
        &self,
        tools: &FfmpegTools,
        path: &Path,
        at: f64,
    ) -> Result<f64, String> {
        const LOOK_BACK: [f64; 5] = [0.0, 3.0, 15.0, 60.0, f64::INFINITY];
        /// Callers hand back times rounded to the millisecond.
        const ROUNDING: f64 = 0.001;

        if at <= ROUNDING {
            return Ok(0.0);
        }
        let mut reached_the_start = false;
        for back in LOOK_BACK {
            if reached_the_start {
                break;
            }
            let from = at - back;
            reached_the_start = from <= 0.0;
            let until = self.start + at + 0.5;
            let interval = if reached_the_start {
                format!("%{until:.3}")
            } else {
                format!("{:.3}%{until:.3}", self.start + from)
            };
            // Old formats leave out when some frames are shown. The time they
            // are decoded at is earlier, and a cut there would keep frames of
            // the part that was removed.
            let args = [
                "-fflags",
                "+genpts",
                "-select_streams",
                &self.video.index.to_string(),
                "-show_entries",
                "packet=pts_time,dts_time,flags",
                "-read_intervals",
                &interval,
                "-of",
                "csv=p=0",
            ]
            .map(String::from);
            let packets = tools.ffprobe(&args, path)?;
            let found = packets
                .lines()
                .filter_map(parse_keyframe)
                .map(|time| time - self.start)
                .filter(|time| *time <= at + ROUNDING)
                .fold(None, |last: Option<f64>, time| {
                    Some(last.map_or(time, |last| last.max(time)))
                });
            if let Some(time) = found {
                return Ok(time.max(0.0));
            }
        }
        Ok(0.0)
    }

    /// True when `track` has something before the first instant of the file.
    /// Phones and some programs trim that way, without deleting anything.
    pub fn starts_hidden(
        &self,
        track: &Track,
        tools: &FfmpegTools,
        path: &Path,
    ) -> Result<bool, String> {
        /// More than what reordering, rounding or the silence that encoders
        /// add can cause.
        const NOTICEABLE: f64 = 0.05;
        let args = [
            "-select_streams",
            &track.index.to_string(),
            "-show_entries",
            "packet=pts_time",
            "-read_intervals",
            "%+#1",
            "-of",
            "csv=p=0",
        ]
        .map(String::from);
        let packets = tools.ffprobe(&args, path)?;
        let first = packets.split([',', '\r', '\n']).next().unwrap_or_default();
        Ok(first
            .parse::<f64>()
            .is_ok_and(|first| first < self.start - NOTICEABLE))
    }

    #[cfg(test)]
    pub fn for_test(extension: &str, tracks: Vec<Track>) -> Self {
        Self {
            extension: extension.into(),
            start: 0.0,
            duration: 60.0,
            video: tracks[0].clone(),
            tracks,
            has_phone_tags: false,
            repeated_creation: None,
            media: MediaProbe {
                duration_ms: 60_000,
                width: 1920,
                height: 1080,
                fps: 30.0,
                video_codec: "h264".into(),
                audio_codec: None,
                audio_bit_rate: None,
                rotation: 0,
                size_bytes: 1_000_000,
                captured_at: None,
            },
        }
    }
}

impl Track {
    #[cfg(test)]
    pub fn for_test(index: usize, kind: TrackKind, codec: &str) -> Self {
        Self {
            index,
            kind,
            codec: codec.into(),
            start: Some(0.0),
            end: None,
            has_b_frames: false,
        }
    }
}

pub fn to_ms(seconds: f64) -> u64 {
    (seconds * 1000.0).round().max(0.0) as u64
}

/// `pts,dts,flags`. The first one is missing if ffmpeg cannot work it out.
fn parse_keyframe(line: &str) -> Option<f64> {
    let mut fields = line.trim().split(',');
    let (pts, dts, flags) = (fields.next()?, fields.next()?, fields.next()?);
    if !flags.starts_with('K') {
        return None;
    }
    pts.parse().or_else(|_| dts.parse()).ok()
}

fn parse_track(stream: &Value) -> Track {
    let is_cover = stream["disposition"]["attached_pic"].as_u64() == Some(1);
    let kind = match stream["codec_type"].as_str() {
        Some("video") if !is_cover => TrackKind::Video,
        Some("audio") => TrackKind::Audio,
        Some("subtitle") => TrackKind::Subtitle,
        _ => TrackKind::Other,
    };
    let start = seconds(&stream["start_time"]);
    let end = seconds(&stream["duration"])
        .map(|duration| start.unwrap_or(0.0) + duration)
        .or_else(|| clock(&stream["tags"]["DURATION"]));
    Track {
        index: stream["index"].as_u64().unwrap_or(0) as usize,
        kind,
        codec: stream["codec_name"]
            .as_str()
            .filter(|name| !matches!(*name, "none" | "unknown"))
            .unwrap_or_default()
            .to_string(),
        start,
        end,
        has_b_frames: stream["has_b_frames"].as_u64().unwrap_or(0) > 0,
    }
}

fn seconds(value: &Value) -> Option<f64> {
    value.as_str()?.parse().ok()
}

/// `00:00:16.233000000`, where Matroska says when a track ends.
fn clock(value: &Value) -> Option<f64> {
    value.as_str()?.split(':').try_fold(0.0, |total, part| {
        Some(total * 60.0 + part.trim().parse::<f64>().ok()?)
    })
}

fn ratio(value: &Value) -> Option<f64> {
    let (over, under) = value.as_str()?.split_once('/')?;
    let (over, under): (f64, f64) = (over.parse().ok()?, under.parse().ok()?);
    (over > 0.0 && under > 0.0).then_some(over / under)
}

/// Clockwise degrees to turn the picture before showing it. ffprobe counts
/// them the other way round, except in the tag of older versions.
fn rotation(stream: &Value) -> i32 {
    let from_matrix = stream["side_data_list"]
        .as_array()
        .into_iter()
        .flatten()
        .find_map(|data| data["rotation"].as_f64())
        .map(|degrees| -degrees);
    let from_tag = || stream["tags"]["rotate"].as_str()?.parse::<f64>().ok();
    (from_matrix.or_else(from_tag).unwrap_or(0.0).round() as i32).rem_euclid(360)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_phone_clip_is_described_with_its_rotation_and_capture_date() {
        let json = json!({
            "format": {
                "start_time": "0.000000", "duration": "12.500000",
                "tags": { "creation_time": "2024-05-01T10:00:00.000000Z" }
            },
            "streams": [
                { "index": 0, "codec_type": "audio", "codec_name": "aac",
                  "bit_rate": "128000" },
                { "index": 1, "codec_type": "video", "codec_name": "hevc",
                  "width": 1920, "height": 1080, "avg_frame_rate": "30000/1001",
                  "side_data_list": [{ "rotation": -90 }] },
                { "index": 2, "codec_type": "data" }
            ]
        });
        let info = SourceInfo::parse(&json, "mov".into(), 42).unwrap();
        assert_eq!(info.video.index, 1);
        assert_eq!(info.media.duration_ms, 12_500);
        assert_eq!(info.media.rotation, 90);
        assert!((info.media.fps - 29.97).abs() < 0.01);
        assert_eq!(info.media.audio_codec.as_deref(), Some("aac"));
        assert_eq!(info.media.audio_bit_rate, Some(128_000));
        assert!(info.media.captured_at.unwrap().starts_with("2024-05-01"));
    }

    #[test]
    fn a_cover_is_not_the_video() {
        let json = json!({
            "format": { "duration": "3" },
            "streams": [
                { "index": 0, "codec_type": "video", "codec_name": "mjpeg",
                  "disposition": { "attached_pic": 1 } }
            ]
        });
        assert!(SourceInfo::parse(&json, "mp4".into(), 1).is_err());
    }

    #[test]
    fn matroska_says_when_a_track_ends_in_a_tag() {
        let tag = json!("00:01:16.233000000");
        assert!((clock(&tag).unwrap() - 76.233).abs() < 1e-6);
        assert_eq!(clock(&json!("soon")), None);
    }

    #[test]
    fn keyframes_without_presentation_time_use_the_decoding_one() {
        assert_eq!(parse_keyframe("10.000000,9.933333,K__"), Some(10.0));
        assert_eq!(parse_keyframe("N/A,9.933333,K__,"), Some(9.933333));
        assert_eq!(parse_keyframe("10.000000,9.933333,___"), None);
    }
}

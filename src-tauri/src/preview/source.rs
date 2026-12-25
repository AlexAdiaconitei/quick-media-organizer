//! What a preview needs to know about a video.

use crate::video::FfmpegTools;
use serde_json::Value;
use std::path::Path;

/// H.264 profiles beyond these are for editing, and browsers refuse them.
const WEB_PIXELS: [&str; 2] = ["yuv420p", "yuvj420p"];
/// Sound that plays inside an MP4.
const WEB_SOUND: [&str; 4] = ["aac", "mp3", "opus", "flac"];

#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    pub duration: f64,
    pub codec: String,
    pub pixels: String,
    /// Frames per second, as ffmpeg writes it.
    pub rate: (u32, u32),
    /// As it is shown, rotation included.
    pub portrait: bool,
    /// Codec of the first sound track.
    pub sound: Option<String>,
}

impl Source {
    pub fn read(tools: &FfmpegTools, path: &Path) -> Result<Self, String> {
        let args = ["-show_format", "-show_streams", "-of", "json"].map(String::from);
        let text = tools.ffprobe(&args, path)?;
        let json = serde_json::from_str(&text).map_err(|error| error.to_string())?;
        Self::parse(&json).ok_or_else(|| "The file has no video that can be shown.".into())
    }

    fn parse(json: &Value) -> Option<Self> {
        let streams = json["streams"].as_array()?;
        let of_kind = |kind: &str| {
            streams.iter().find(|stream| {
                stream["codec_type"] == kind && stream["disposition"]["attached_pic"] != 1
            })
        };
        let video = of_kind("video")?;
        let seconds = |value: &Value| value.as_str()?.parse::<f64>().ok();
        let duration = seconds(&json["format"]["duration"])
            .or_else(|| seconds(&video["duration"]))
            .filter(|duration| duration.is_finite() && *duration > 0.0)?;
        let side = |name: &str| video[name].as_u64().unwrap_or(0);
        let turned = video["side_data_list"]
            .as_array()
            .into_iter()
            .flatten()
            .find_map(|data| data["rotation"].as_i64())
            .is_some_and(|degrees| degrees % 180 != 0);
        Some(Self {
            duration,
            codec: video["codec_name"].as_str().unwrap_or_default().into(),
            pixels: video["pix_fmt"].as_str().unwrap_or_default().into(),
            rate: [&video["avg_frame_rate"], &video["r_frame_rate"]]
                .into_iter()
                .find_map(|rate| parse_rate(rate.as_str()?))
                .unwrap_or((30, 1)),
            portrait: (side("height") > side("width")) != turned,
            sound: of_kind("audio").map(|sound| {
                let codec = sound["codec_name"].as_str();
                codec.unwrap_or_default().to_string()
            }),
        })
    }

    /// Whether the same video in an MP4 has a chance. `hevc` is what the
    /// webview says about itself: it depends on what the system has installed.
    pub fn plays_in_mp4(&self, hevc: bool) -> bool {
        match self.codec.as_str() {
            "h264" => WEB_PIXELS.contains(&self.pixels.as_str()),
            "vp9" | "av1" => true,
            "hevc" => hevc,
            _ => false,
        }
    }

    pub fn sound_plays(&self) -> bool {
        self.sound
            .as_deref()
            .is_none_or(|codec| WEB_SOUND.contains(&codec))
    }
}

/// Rates out of the ordinary come from variable or damaged videos. They are
/// brought to one that can be encoded.
fn parse_rate(text: &str) -> Option<(u32, u32)> {
    let (frames, seconds) = text.split_once('/')?;
    let (frames, seconds): (u32, u32) = (frames.parse().ok()?, seconds.parse().ok()?);
    if frames == 0 || seconds == 0 {
        return None;
    }
    match f64::from(frames) / f64::from(seconds) {
        rate if rate > 60.5 => Some((60, 1)),
        rate if rate < 1.0 => Some((1, 1)),
        _ => Some((frames, seconds)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parse(video: Value, sound: Option<&str>) -> Source {
        let mut streams = vec![video];
        streams.extend(sound.map(|codec| json!({ "codec_type": "audio", "codec_name": codec })));
        Source::parse(&json!({ "format": { "duration": "12.5" }, "streams": streams })).unwrap()
    }

    #[test]
    fn only_what_browsers_decode_is_worth_a_copy() {
        let video = |codec: &str, pixels: &str| {
            parse(
                json!({ "codec_type": "video", "codec_name": codec, "pix_fmt": pixels }),
                Some("ac3"),
            )
        };
        assert!(video("h264", "yuv420p").plays_in_mp4(false));
        assert!(!video("h264", "yuv422p10le").plays_in_mp4(true));
        assert!(!video("hevc", "yuv420p").plays_in_mp4(false));
        assert!(video("hevc", "yuv420p10le").plays_in_mp4(true));
        assert!(!video("mpeg2video", "yuv420p").plays_in_mp4(true));
        assert!(!video("h264", "yuv420p").sound_plays());
    }

    #[test]
    fn a_rotated_phone_video_is_portrait() {
        let video = |rotation: i64| {
            parse(
                json!({
                    "codec_type": "video", "width": 1920, "height": 1080,
                    "avg_frame_rate": "30000/1001",
                    "side_data_list": [{ "rotation": rotation }],
                }),
                None,
            )
        };
        assert!(video(-90).portrait && !video(180).portrait);
        assert_eq!(video(0).rate, (30_000, 1001));
        assert!(video(0).sound_plays());
    }

    #[test]
    fn strange_frame_rates_become_usable_ones() {
        assert_eq!(parse_rate("90000/1"), Some((60, 1)));
        assert_eq!(parse_rate("1/10"), Some((1, 1)));
        assert_eq!(parse_rate("0/0"), None);
    }
}

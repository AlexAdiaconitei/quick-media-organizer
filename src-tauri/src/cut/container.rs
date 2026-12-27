//! Which file a cut ends up in and which tracks travel to it. Pure.

use super::probe::{SourceInfo, Track, TrackKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Container {
    Mp4,
    M4v,
    Mov,
    ThreeGp,
    Mkv,
    Webm,
    Avi,
}

impl Container {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::M4v => "m4v",
            Self::Mov => "mov",
            Self::ThreeGp => "3gp",
            Self::Mkv => "mkv",
            Self::Webm => "webm",
            Self::Avi => "avi",
        }
    }

    pub fn muxer(self) -> &'static str {
        match self {
            // By name, ffmpeg would treat `.m4v` as an iPod file and refuse
            // codecs that MP4 accepts.
            Self::Mp4 | Self::M4v => "mp4",
            Self::Mov => "mov",
            Self::ThreeGp => "3gp",
            Self::Mkv => "matroska",
            Self::Webm => "webm",
            Self::Avi => "avi",
        }
    }

    pub fn is_mov_family(self) -> bool {
        matches!(self, Self::Mp4 | Self::M4v | Self::Mov | Self::ThreeGp)
    }

    /// Where the streams fit untouched: the source's own container when it can
    /// be written reliably, otherwise MP4 or, failing that, Matroska.
    pub fn for_copy(source: &SourceInfo) -> Self {
        match source.extension.as_str() {
            "mp4" => return Self::Mp4,
            "m4v" => return Self::M4v,
            "mov" => return Self::Mov,
            "3gp" => return Self::ThreeGp,
            "mkv" => return Self::Mkv,
            "webm" => return Self::Webm,
            // AVI stores no presentation times, so reordered frames break.
            "avi" if !source.video.has_b_frames && !is_modern(&source.video.codec) => {
                return Self::Avi
            }
            _ => {}
        }
        let fits_mp4 = (is_modern(&source.video.codec) || source.video.codec == "mpeg4")
            && source
                .tracks
                .iter()
                .filter(|track| track.kind == TrackKind::Audio)
                .all(|track| MP4_AUDIO.contains(&track.codec.as_str()));
        if fits_mp4 {
            Self::Mp4
        } else {
            Self::Mkv
        }
    }

    pub fn for_encode(source: &SourceInfo) -> Self {
        match source.extension.as_str() {
            "m4v" => Self::M4v,
            "mov" => Self::Mov,
            "mkv" => Self::Mkv,
            _ => Self::Mp4,
        }
    }
}

const MP4_AUDIO: &[&str] = &["aac", "ac3", "eac3", "mp3", "mp2", "alac", "opus"];
const TEXT_SUBTITLES: &[&str] = &["mov_text", "subrip", "ass", "ssa", "webvtt", "text"];

fn is_modern(codec: &str) -> bool {
    matches!(codec, "h264" | "hevc" | "av1" | "vp9")
}

/// One track of the source and how it is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MappedTrack {
    pub source_index: usize,
    pub kind: TrackKind,
    /// Codec argument while it sits in a temporary Matroska segment.
    pub in_segment: &'static str,
    /// Codec argument in the final file.
    pub in_output: &'static str,
}

pub struct TrackSelection {
    pub tracks: Vec<MappedTrack>,
    /// Some track of the source has no place in the result.
    pub dropped_any: bool,
}

impl TrackSelection {
    /// Asked for, so it does not count as something that did not fit.
    pub fn drop_audio(&mut self) {
        self.tracks.retain(|track| track.kind != TrackKind::Audio);
    }
}

/// The main video, every audio track and the subtitles `container` can hold.
/// Data tracks (time code, telemetry), covers and unknown codecs stay behind.
pub fn select_tracks(source: &SourceInfo, container: Container) -> TrackSelection {
    let mut tracks = Vec::new();
    let mut dropped_any = false;
    for track in &source.tracks {
        let codecs = if track.index == source.video.index {
            Some(("copy", "copy"))
        } else {
            match track.kind {
                TrackKind::Audio if !track.codec.is_empty() => Some(("copy", "copy")),
                TrackKind::Subtitle => subtitle_codecs(track, container),
                _ => None,
            }
        };
        match codecs {
            Some((in_segment, in_output)) => tracks.push(MappedTrack {
                source_index: track.index,
                kind: track.kind,
                in_segment,
                in_output,
            }),
            None => dropped_any = true,
        }
    }
    TrackSelection {
        tracks,
        dropped_any,
    }
}

fn subtitle_codecs(track: &Track, container: Container) -> Option<(&'static str, &'static str)> {
    let codec = track.codec.as_str();
    let is_text = TEXT_SUBTITLES.contains(&codec);
    // Matroska holds every text format except the one of MP4.
    let in_segment = if codec == "mov_text" { "srt" } else { "copy" };
    match container {
        Container::Mkv if codec == "mov_text" => Some((in_segment, "srt")),
        Container::Mkv if is_text => Some(("copy", "copy")),
        Container::Mkv => matches!(codec, "hdmv_pgs_subtitle" | "dvd_subtitle" | "dvb_subtitle")
            .then_some(("copy", "copy")),
        Container::Webm => is_text.then_some((in_segment, "webvtt")),
        Container::Avi => None,
        _ => is_text.then_some((in_segment, "mov_text")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(extension: &str, codecs: &[(TrackKind, &str)]) -> SourceInfo {
        let tracks: Vec<Track> = codecs
            .iter()
            .enumerate()
            .map(|(index, (kind, codec))| Track::for_test(index, *kind, codec))
            .collect();
        SourceInfo::for_test(extension, tracks)
    }

    #[test]
    fn camera_streams_move_to_a_container_that_plays_anywhere() {
        use TrackKind::{Audio, Video};
        let cases = [
            ("mts", "h264", "ac3", Container::Mp4),
            ("ts", "hevc", "aac", Container::Mp4),
            ("m2ts", "h264", "dts", Container::Mkv),
            ("mpg", "mpeg2video", "mp2", Container::Mkv),
            ("webm", "vp8", "vorbis", Container::Webm),
            ("mov", "prores", "pcm_s16le", Container::Mov),
            ("avi", "mjpeg", "pcm_u8", Container::Avi),
            ("avi", "h264", "mp3", Container::Mp4),
        ];
        for (extension, video, audio, expected) in cases {
            let source = source(extension, &[(Video, video), (Audio, audio)]);
            assert_eq!(Container::for_copy(&source), expected, ".{extension}");
        }
    }

    #[test]
    fn every_audio_track_stays_and_data_tracks_are_reported() {
        use TrackKind::{Audio, Other, Subtitle, Video};
        let source = source(
            "mp4",
            &[
                (Video, "h264"),
                (Audio, "aac"),
                (Audio, "aac"),
                (Subtitle, "mov_text"),
                (Other, "bin_data"),
            ],
        );
        let selection = select_tracks(&source, Container::Mp4);
        let kept: Vec<usize> = selection.tracks.iter().map(|t| t.source_index).collect();
        assert_eq!(kept, [0, 1, 2, 3]);
        assert!(selection.dropped_any);
        assert_eq!(selection.tracks[3].in_segment, "srt");
        assert_eq!(selection.tracks[3].in_output, "mov_text");
    }

    #[test]
    fn picture_subtitles_only_fit_in_matroska() {
        let source = source(
            "mts",
            &[
                (TrackKind::Video, "h264"),
                (TrackKind::Subtitle, "hdmv_pgs_subtitle"),
            ],
        );
        assert!(select_tracks(&source, Container::Mp4).dropped_any);
        assert!(!select_tracks(&source, Container::Mkv).dropped_any);
    }
}

//! ffmpeg arguments of a cut. Pure.

use super::container::{Container, MappedTrack};
use super::probe::{SourceInfo, TrackKind};
use crate::batch::video_backend::VideoEncodeAttempt;
use crate::batch::AudioMode;

/// Seeking a hair after a keyframe finds it; seeking right on it may find the
/// one before because of rounding.
const PAST_KEYFRAME: f64 = 0.002;

/// ffmpeg seeks this much earlier than asked when frames are reordered, except
/// in MP4 (`3 * AV_TIME_BASE / 23` in `ffmpeg_demux.c`).
const REORDER_MARGIN: f64 = 3.0 / 23.0;

/// Transport streams have no index: aim early and drop what comes too soon.
const UNINDEXED_MARGIN: f64 = 0.5;

/// More than the hidden sound that MP4 files give out: at most a second.
const HIDDEN_SOUND: f64 = 3.0;

/// One stretch of the source, in seconds from its first instant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span {
    pub start: f64,
    /// `None` runs to the end of the file.
    pub end: Option<f64>,
}

/// Where a file goes and what it holds.
pub struct Target<'a> {
    pub container: Container,
    pub tracks: &'a [MappedTrack],
    /// True for a temporary piece that will be joined later.
    pub is_segment: bool,
    /// The source has frames before its first instant, which must stay hidden.
    /// Only MP4 and its relatives can say so, also in the segments.
    pub starts_hidden: bool,
    /// The sound has a hidden beginning, which ffmpeg discards again after
    /// every seek, although it is not there.
    pub skips_sound: bool,
    pub source: &'a SourceInfo,
}

/// Arguments before and after `-i <file>`.
#[derive(Debug, PartialEq)]
pub struct Arguments {
    pub input: Vec<String>,
    pub output: Vec<String>,
}

/// Copies `span`, whose start must be a keyframe or 0, without re-encoding.
pub fn copy_span(span: Span, target: &Target<'_>) -> Arguments {
    let span = Span {
        end: span.end.or_else(|| visible_end(target.source)),
        ..span
    };
    // AVI and MPEG-PS leave presentation times out.
    let mut input = strings(&["-fflags", "+genpts"]);
    let mut output = target.maps();
    output.extend(target.codecs());

    let mut seek = 0.0;
    let mut early_subtitles = None;
    if span.start > 0.0 {
        seek = (span.start + seek_correction(target.source)).max(0.0);
        input.extend(["-ss".into(), format!("{seek:.4}")]);
        // Everything before the keyframe goes: sound that would play without a
        // picture, and frames that need the part that was removed.
        let keyframe = span.start - seek;
        output.extend(["-bsf:v".into(), drop_before(keyframe - 0.0015)]);
        if target.has(TrackKind::Audio) {
            output.extend(["-bsf:a".into(), drop_before(keyframe - 0.025)]);
        }
        early_subtitles = Some(drop_before(keyframe - 0.025));
    }
    push_end(&mut input, &mut output, span, seek);
    if target.has(TrackKind::Subtitle) {
        push_subtitle_filters(&mut output, early_subtitles, shorten_to_end(span, seek));
    }
    if !target.is_segment {
        // Without this ffmpeg leaves the capture date out.
        output.extend(strings(&["-map_metadata", "0"]));
        output.extend(target.creation_date());
    }
    output.extend(target.container_flags(span.start <= 0.0));
    Arguments { input, output }
}

/// Re-encodes `span` with the settings behind `attempt`.
pub fn encode_span(span: Span, attempt: &VideoEncodeAttempt, target: &Target<'_>) -> Arguments {
    let mut input = attempt.input_flags.clone();
    let mut output = target.maps();
    // Decoding from earlier gives the discarded sound time to pass.
    let early = if target.skips_sound {
        HIDDEN_SOUND.min(span.start)
    } else {
        0.0
    };
    if span.start - early > 0.0 {
        input.extend(["-ss".into(), format!("{:.3}", span.start - early)]);
    }
    if early > 0.0 {
        output.extend(["-ss".into(), format!("{early:.3}")]);
    }
    output.extend(encoder_flags(attempt));
    push_end(&mut input, &mut output, span, span.start);
    if target.has(TrackKind::Subtitle) {
        let early = (span.start > 0.0).then(|| drop_before(0.0));
        push_subtitle_filters(&mut output, early, shorten_to_end(span, span.start));
    }
    for (position, track) in target.tracks.iter().enumerate() {
        if track.kind == TrackKind::Subtitle {
            output.extend([format!("-c:{position}"), target.codec_of(track).into()]);
        }
    }
    // Copied packets are not cut by the decoder.
    if span.start > 0.0 && attempt.audio == AudioMode::Copy {
        output.extend(strings(&["-copypriorss:a", "0"]));
    }
    let keeps_metadata = |flags: &[String]| flags == ["-map_metadata", "0"];
    if !target.is_segment && attempt.output_flags.windows(2).any(keeps_metadata) {
        output.extend(target.creation_date());
    }
    if !target.is_segment && wants_faststart(attempt) {
        output.extend(strings(&["-movflags", "+faststart"]));
    }
    output.extend(target.container_flags(false));
    Arguments { input, output }
}

/// Joins the segments named in a concat list. The source is a second input,
/// only for its metadata: segments do not carry all of it.
pub fn join(
    source_path: &str,
    target: &Target<'_>,
    keep_metadata: bool,
    faststart: bool,
) -> Arguments {
    let mut output = strings(&["-i", source_path, "-map", "0"]);
    output.extend(target.codecs());
    if keep_metadata {
        output.extend(strings(&["-map_metadata", "1"]));
        output.extend(target.creation_date());
        for (position, track) in target.tracks.iter().enumerate() {
            output.extend([
                format!("-map_metadata:s:{position}"),
                format!("1:s:{}", track.source_index),
            ]);
        }
    } else {
        output.extend(strings(&["-map_metadata", "-1"]));
    }
    if faststart {
        output.extend(strings(&["-movflags", "+faststart"]));
    }
    output.extend(target.container_flags(true));
    let mut input = Vec::new();
    if target.starts_hidden {
        // Otherwise the hidden sound, shorter than the hidden picture, would
        // count as the beginning.
        input.extend(strings(&["-copyts"]));
    }
    input.extend(strings(&["-f", "concat", "-safe", "0"]));
    // By default every frame is converted to another layout and back, a
    // quarter of the time. It only serves pieces with different codec headers,
    // which happens when each one takes them from the stream.
    if !is_unindexed(target.source) {
        input.extend(strings(&["-auto_convert", "0"]));
    }
    Arguments { input, output }
}

pub fn wants_faststart(attempt: &VideoEncodeAttempt) -> bool {
    attempt.output_flags.iter().any(|flag| flag == "+faststart")
}

impl Target<'_> {
    fn has(&self, kind: TrackKind) -> bool {
        self.tracks.iter().any(|track| track.kind == kind)
    }

    fn maps(&self) -> Vec<String> {
        self.tracks
            .iter()
            .flat_map(|track| ["-map".into(), format!("0:{}", track.source_index)])
            .collect()
    }

    fn codec_of(&self, track: &MappedTrack) -> &'static str {
        if self.is_segment && !self.starts_hidden {
            track.in_segment
        } else {
            track.in_output
        }
    }

    fn codecs(&self) -> Vec<String> {
        self.tracks
            .iter()
            .enumerate()
            .flat_map(|(position, track)| {
                [format!("-c:{position}"), self.codec_of(track).to_string()]
            })
            .collect()
    }

    fn creation_date(&self) -> Vec<String> {
        let date = self.source.repeated_creation.iter();
        date.flat_map(|date| ["-metadata".into(), format!("creation_time={date}")])
            .collect()
    }

    fn container_flags(&self, from_the_start: bool) -> Vec<String> {
        let negative_times = if self.starts_hidden && from_the_start {
            "disabled"
        } else {
            "make_zero"
        };
        // Chapters would point at the times of the uncut video.
        let mut flags = strings(&["-map_chapters", "-1", "-avoid_negative_ts", negative_times]);
        // Writing packet by packet makes a long copy a fifth slower.
        flags.extend(strings(&["-flush_packets", "0"]));
        if self.is_segment && self.starts_hidden {
            flags.extend(strings(&["-f", "mov"]));
            return flags;
        }
        if self.is_segment {
            // Checksums are of no use in a file that lives for seconds.
            flags.extend(strings(&["-write_crc32", "0", "-f", "matroska"]));
            return flags;
        }
        if self.container.is_mov_family() && self.source.has_phone_tags {
            flags.extend(strings(&["-movflags", "+use_metadata_tags"]));
        }
        flags.extend(strings(&["-f", self.container.muxer()]));
        flags
    }
}

/// Apple players only open HEVC under this tag.
pub fn apple_hevc_tag(container: Container, is_hevc: bool) -> Vec<String> {
    if is_hevc && container.is_mov_family() {
        strings(&["-tag:v", "hvc1"])
    } else {
        Vec::new()
    }
}

/// The encoder part of a batch attempt. The rest concerns the final file, and
/// a Matroska segment would refuse the tag.
fn encoder_flags(attempt: &VideoEncodeAttempt) -> Vec<String> {
    let mut kept = Vec::new();
    let mut flags = attempt.output_flags.iter();
    while let Some(flag) = flags.next() {
        if matches!(flag.as_str(), "-map" | "-tag:v" | "-movflags") {
            flags.next();
        } else {
            kept.push(flag.clone());
        }
    }
    kept
}

fn seek_correction(source: &SourceInfo) -> f64 {
    if is_unindexed(source) {
        return -UNINDEXED_MARGIN;
    }
    if source.video.has_b_frames && !is_mov_family(source) {
        REORDER_MARGIN + PAST_KEYFRAME
    } else {
        PAST_KEYFRAME
    }
}

/// MP4 and its relatives can have frames after the end, which a copy would
/// take along.
fn visible_end(source: &SourceInfo) -> Option<f64> {
    const ROUNDING: f64 = 0.001;
    is_mov_family(source).then_some(source.duration + ROUNDING)
}

pub fn is_mov_family(source: &SourceInfo) -> bool {
    matches!(source.extension.as_str(), "mp4" | "m4v" | "mov" | "3gp")
}

fn is_unindexed(source: &SourceInfo) -> bool {
    matches!(source.extension.as_str(), "mts" | "m2ts" | "ts" | "mpg")
}

fn drop_before(time: f64) -> String {
    format!("noise=drop='gt(pts,nopts)*lt(pts*tb,{time:.4})'")
}

/// The limit on the input stops the reading; subtitles only obey the one on
/// the output.
fn push_end(input: &mut Vec<String>, output: &mut Vec<String>, span: Span, seek: f64) {
    if let Some(end) = span.end {
        input.extend(["-to".into(), format!("{end:.3}")]);
        output.extend(["-t".into(), format!("{:.4}", end - seek)]);
    }
}

fn push_subtitle_filters(output: &mut Vec<String>, early: Option<String>, late: Option<String>) {
    let filters: Vec<String> = early.into_iter().chain(late).collect();
    if !filters.is_empty() {
        output.extend(["-bsf:s".into(), filters.join(",")]);
    }
}

/// A subtitle still on screen at the end would make the file longer than its
/// picture.
fn shorten_to_end(span: Span, seek: f64) -> Option<String> {
    let last = span.end? - seek;
    Some(format!("setts=duration='min(DURATION,{last:.4}/TB-PTS)'"))
}

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| value.to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::super::container::select_tracks;
    use super::super::probe::Track;
    use super::*;

    fn copy_arguments(extension: &str, has_b_frames: bool, start: f64) -> String {
        let mut video = Track::for_test(0, TrackKind::Video, "h264");
        video.has_b_frames = has_b_frames;
        let audio = Track::for_test(1, TrackKind::Audio, "aac");
        let source = SourceInfo::for_test(extension, vec![video, audio]);
        let selection = select_tracks(&source, Container::Mp4);
        let arguments = copy_span(
            Span {
                start,
                end: Some(25.0),
            },
            &Target {
                container: Container::Mp4,
                tracks: &selection.tracks,
                is_segment: false,
                starts_hidden: false,
                skips_sound: false,
                source: &source,
            },
        );
        format!(
            "{} -i {}",
            arguments.input.join(" "),
            arguments.output.join(" ")
        )
    }

    #[test]
    fn the_seek_comes_before_the_input_and_just_past_the_keyframe() {
        let arguments = copy_arguments("mp4", true, 10.0);
        assert!(
            arguments.starts_with("-fflags +genpts -ss 10.0020 -to 25.000 -i "),
            "{arguments}"
        );
        // Matroska: ffmpeg subtracts 130 ms on its own.
        assert!(copy_arguments("mkv", true, 10.0).contains("-ss 10.1324 "));
        assert!(copy_arguments("mkv", false, 10.0).contains("-ss 10.0020 "));
        assert!(copy_arguments("mts", true, 10.0).contains("-ss 9.5000 "));
    }

    #[test]
    fn a_cut_from_the_beginning_neither_seeks_nor_drops() {
        let arguments = copy_arguments("mp4", true, 0.0);
        assert!(!arguments.contains("-ss"), "{arguments}");
        assert!(!arguments.contains("-bsf"), "{arguments}");
    }
}

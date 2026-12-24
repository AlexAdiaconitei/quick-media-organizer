//! Decides whether a finished cut can be trusted.

use super::probe::{SourceInfo, TrackKind};
use super::CutError;
use crate::video::FfmpegTools;
use std::path::Path;
use std::sync::atomic::AtomicBool;

/// Picture and sound further apart than this are noticeable.
const MAX_OFFSET: f64 = 0.1;

/// What a file made from one or more pieces of `source` should look like.
pub struct Expected<'a> {
    pub source: &'a SourceInfo,
    /// Where the first piece starts in the source.
    pub first_start: f64,
    /// Source audio tracks that should be there.
    pub audio: &'a [usize],
    pub duration: f64,
    pub pieces: usize,
}

impl Expected<'_> {
    /// Copied pieces keep whole frames at both ends, and a slideshow-like
    /// video has very long ones. A piece that started one keyframe early
    /// would bring back seconds of what was removed, so there is no slack for
    /// that.
    fn tolerance(&self) -> f64 {
        let fps = self.source.media.fps;
        let frame = if fps > 0.0 { 1.0 / fps } else { 0.04 };
        self.pieces as f64 * (0.4 + 4.0 * frame)
    }

    /// Duration, tracks and a common start, without decoding anything.
    /// Returns the real duration.
    pub fn check_structure(&self, tools: &FfmpegTools, file: &Path) -> Result<f64, CutError> {
        let found = SourceInfo::read(tools, file).map_err(CutError::Unreliable)?;
        let difference = (found.duration - self.duration).abs();
        if difference > self.tolerance() {
            return Err(CutError::Unreliable(format!(
                "It lasts {:.3} s instead of {:.3} s.",
                found.duration, self.duration
            )));
        }
        let audio: Vec<_> = found
            .tracks
            .iter()
            .filter(|track| track.kind == TrackKind::Audio)
            .collect();
        if audio.len() != self.audio.len() {
            return Err(CutError::Unreliable("An audio track is missing.".into()));
        }
        let Some(video_start) = found.video.start else {
            return Err(CutError::Unreliable("There is no picture.".into()));
        };
        for (track, &source_index) in audio.iter().zip(self.audio) {
            let original = self.source.tracks.iter().find(|t| t.index == source_index);
            let wanted = original.map_or(0.0, |track| self.expected_offset(track.start));
            let silent = original
                .and_then(|track| Some(track.start? + track.duration? - self.source.start))
                .is_some_and(|end| end <= self.first_start + MAX_OFFSET);
            match track.start {
                Some(start) if (start - video_start - wanted).abs() < MAX_OFFSET => {}
                _ if silent => {}
                Some(start) => {
                    return Err(CutError::Unreliable(format!(
                        "Sound and picture start {:.3} s apart.",
                        (start - video_start).abs()
                    )))
                }
                None => return Err(CutError::Unreliable("An audio track is empty.".into())),
            }
        }
        Ok(found.duration)
    }

    /// Seconds from the first picture to the first sound. Only differs from
    /// zero when the source already was like that.
    fn expected_offset(&self, audio_start: Option<f64>) -> f64 {
        let Some(audio_start) = audio_start else {
            return 0.0;
        };
        if self.first_start > 0.0 {
            (audio_start - self.source.start - self.first_start).max(0.0)
        } else {
            audio_start - self.source.video.start.unwrap_or(self.source.start)
        }
    }
}

/// Decodes a couple of seconds at both ends and around every join.
pub fn check_playback(
    tools: &FfmpegTools,
    file: &Path,
    duration: f64,
    joins: &[f64],
    cancel: &AtomicBool,
) -> Result<(), CutError> {
    /// Each one is a decoder with its own threads.
    const AT_ONCE: usize = 3;

    let mut windows = vec![0.0, (duration - 2.0).max(0.0)];
    windows.extend(joins.iter().map(|join| (join - 1.0).max(0.0)));
    for group in windows.chunks(AT_ONCE) {
        std::thread::scope(|scope| {
            let checks: Vec<_> = group
                .iter()
                .map(|&from| scope.spawn(move || check_window(tools, file, from, cancel)))
                .collect();
            checks.into_iter().try_for_each(|check| {
                check
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
        })?;
    }
    Ok(())
}

fn check_window(
    tools: &FfmpegTools,
    file: &Path,
    from: f64,
    cancel: &AtomicBool,
) -> Result<(), CutError> {
    let complaints = tools
        .decode(file, from, 2.0, cancel)
        .map_err(CutError::from_ffmpeg)?;
    match complaints.lines().find(|line| is_damage(line)) {
        Some(line) => Err(CutError::Unreliable(line.trim().to_string())),
        None => Ok(()),
    }
}

fn is_damage(line: &str) -> bool {
    // The measuring sink rounds times to whole frames; the file is fine.
    !line.trim().is_empty() && !line.contains("monotonically increasing dts to muxer")
}

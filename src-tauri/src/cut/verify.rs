//! Decides whether a finished cut can be trusted.

use super::probe::{SourceInfo, Track, TrackKind};
use super::CutError;
use crate::video::FfmpegTools;
use std::path::Path;
use std::sync::atomic::AtomicBool;

/// Picture and sound further apart than this are noticeable.
const MAX_OFFSET: f64 = 0.1;

/// Less sound than this may leave nothing at all in the result. The picture
/// always leaves some frame.
const SLIVER: f64 = 0.25;

/// Seconds decoded at a time to look for damage.
const WINDOW: f64 = 2.0;

/// What a file made from one or more pieces of `source` should look like.
pub struct Expected<'a> {
    pub source: &'a SourceInfo,
    /// Start and end of each piece, in seconds of the source.
    pub pieces: Vec<(f64, f64)>,
    /// Source audio tracks that should be there.
    pub audio: &'a [usize],
}

/// When a track should be heard or seen in the result.
struct Presence {
    start: f64,
    /// Pieces that go by before that.
    late_by: usize,
    /// `None` when the source does not say how long the track is.
    end: Option<f64>,
    /// Without the gaps.
    length: f64,
}

impl Expected<'_> {
    /// Copied pieces keep whole frames at both ends, and a slideshow-like
    /// video has very long ones. A piece that started one keyframe early
    /// would bring back seconds of what was removed, so there is no slack for
    /// that.
    fn tolerance(&self) -> f64 {
        self.pieces.len() as f64 * self.tolerance_per_piece()
    }

    fn tolerance_per_piece(&self) -> f64 {
        let fps = self.source.media.fps;
        let frame = if fps > 0.0 { 1.0 / fps } else { 0.04 };
        0.4 + 4.0 * frame
    }

    fn duration(&self) -> f64 {
        self.pieces.iter().map(|(start, end)| end - start).sum()
    }

    /// Duration, tracks, a common start and how far each one reaches, without
    /// decoding anything. Returns the real duration.
    pub fn check_structure(&self, tools: &FfmpegTools, file: &Path) -> Result<f64, CutError> {
        let unreliable = |why: String| Err(CutError::Unreliable(why));
        let found = SourceInfo::read(tools, file).map_err(CutError::Unreliable)?;
        let duration = self.duration();
        // Sound may go on after the picture. Without it, the file ends there.
        let shortest = match self.presence(&self.source.video) {
            Some(video) if self.audio.is_empty() => video
                .end
                .map_or(duration, |end| duration.min(end - video.start)),
            _ => duration,
        };
        if found.duration < shortest - self.tolerance()
            || found.duration > duration + self.tolerance()
        {
            return unreliable(format!(
                "It lasts {:.3} s instead of {duration:.3} s.",
                found.duration
            ));
        }
        let Some(video_start) = found.video.start else {
            return unreliable("There is no picture.".into());
        };
        let Some(video) = self.presence(&self.source.video) else {
            return unreliable("There is no picture in those parts.".into());
        };
        // The longest track decides the duration of the file, so another one
        // that ends early would go unnoticed.
        let reach = |track: &Track, wanted: Option<f64>| match (track.end, wanted) {
            (Some(end), Some(wanted)) => {
                let missing = (wanted - video.start) - (end - video_start);
                if missing > self.tolerance() {
                    Err(CutError::Unreliable(format!(
                        "The {:?} track ends {missing:.3} s early.",
                        track.kind
                    )))
                } else {
                    Ok(())
                }
            }
            _ => Ok(()),
        };
        reach(&found.video, video.end.or(Some(duration)))?;

        let wanted: Vec<Option<Presence>> = self
            .audio
            .iter()
            .map(|index| {
                let track = self.source.tracks.iter().find(|t| t.index == *index)?;
                self.presence(track).filter(|sound| sound.length >= SLIVER)
            })
            .collect();
        let audio: Vec<&Track> = found
            .tracks
            .iter()
            .filter(|track| track.kind == TrackKind::Audio)
            .collect();
        // Some containers leave out a track that has no sound in the pieces.
        let audible: Vec<&Presence> = wanted.iter().flatten().collect();
        let pairs: Vec<(&Track, &Presence)> = if audio.len() == wanted.len() {
            let pairs = audio.into_iter().zip(&wanted);
            pairs
                .filter_map(|(track, wanted)| Some((track, wanted.as_ref()?)))
                .collect()
        } else if audio.len() == audible.len() {
            audio.into_iter().zip(audible).collect()
        } else {
            return unreliable("An audio track is missing.".into());
        };
        for (track, wanted) in pairs {
            let Some(start) = track.start else {
                return unreliable("An audio track is empty.".into());
            };
            // Only differs from zero when the source already was like that.
            let apart = (start - video_start) - (wanted.start - video.start);
            // The frames that every piece has in excess delay what follows,
            // picture and sound alike. Within its piece this was checked
            // before joining.
            let slack = wanted.late_by as f64 * self.tolerance_per_piece();
            if apart.abs() >= MAX_OFFSET + slack {
                return unreliable(format!("Sound and picture start {apart:.3} s apart."));
            }
            reach(track, wanted.end)?;
        }
        Ok(found.duration)
    }

    /// Where a track of the source ends up. `None` if it is not in the pieces.
    fn presence(&self, track: &Track) -> Option<Presence> {
        let first = track.start.unwrap_or(self.source.start) - self.source.start;
        let last = track.end.map(|end| end - self.source.start);
        let mut start = None;
        let mut late_by = 0;
        let mut end = 0.0;
        let mut length = 0.0;
        let mut before = 0.0;
        for (index, &(from, to)) in self.pieces.iter().enumerate() {
            let enters = first.max(from);
            let leaves = last.map_or(to, |last| last.min(to));
            if leaves > enters {
                if start.is_none() {
                    start = Some(before + enters - from);
                    late_by = index;
                }
                end = before + leaves - from;
                length += leaves - enters;
            }
            before += to - from;
        }
        Some(Presence {
            start: start?,
            late_by,
            end: last.map(|_| end),
            length,
        })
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

    let mut windows = vec![0.0, (duration - WINDOW).max(0.0)];
    windows.extend(joins.iter().map(|join| (join - 1.0).max(0.0)));
    for group in windows.chunks(AT_ONCE) {
        std::thread::scope(|scope| {
            let checks: Vec<_> = group
                .iter()
                .map(|&from| scope.spawn(move || check_window(tools, file, from, duration, cancel)))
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
    duration: f64,
    cancel: &AtomicBool,
) -> Result<(), CutError> {
    let complaints = tools
        .decode(file, from, WINDOW, cancel)
        .map_err(CutError::from_ffmpeg)?;
    let mut damage: Vec<&str> = complaints.lines().filter(|line| is_damage(line)).collect();
    if from + WINDOW >= duration && damage.last().is_some_and(|line| is_opus_farewell(line)) {
        damage.pop();
    }
    match damage.first() {
        Some(line) => Err(CutError::Unreliable(line.trim().to_string())),
        None => Ok(()),
    }
}

/// ffmpeg 8.0 says this once at the end of any Matroska file with Opus.
fn is_opus_farewell(line: &str) -> bool {
    line.starts_with("[opus @") && line.contains("Error parsing Opus packet header")
}

fn is_damage(line: &str) -> bool {
    // The measuring sink rounds times to whole frames; the file is fine.
    !line.trim().is_empty() && !line.contains("monotonically increasing dts to muxer")
}

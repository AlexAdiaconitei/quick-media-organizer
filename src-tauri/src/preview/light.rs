//! The 540p version, for videos the webview cannot decode.
//!
//! It is made in pieces of about four seconds, each a file that is complete
//! from the moment it has its name. They can be watched while the rest is
//! being made, and made in any order: where the user looks goes first. Whatever
//! interrupts it only costs the piece at hand.
//!
//! ```text
//! <key>.light/light.json      what the pieces are like
//! <key>.light/init_00012.mp4  header of the pieces from 12 on, up to the next
//! <key>.light/00012.m4s
//! ```

use super::process::{background_ffmpeg, give_way, prompt_ffmpeg, run};
use super::source::Source;
use crate::batch::video_backend::{resolve_video_encoding, VideoEncodeAttempt};
use crate::batch::{
    AudioMode, HardwareAcceleration, VideoBackend, VideoBackendCapability, VideoCodec,
    VideoSettings,
};
use crate::encoder_gate::{EncoderGate, GpuLoan};
use crate::readers::Reading;
use crate::video::{FfmpegTools, CANCELLED};
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

const PLAN_FILE: &str = "light.json";
const PLAN_VERSION: u32 = 1;
/// One keyframe per second, so that jumping around is quick.
const KEYFRAMES_PER_PIECE: u32 = 4;
/// ffmpeg moves everything when some sound comes before zero, which encoders
/// need. Starting later keeps every frame on its time, and the player takes
/// this away again.
pub const TIME_OFFSET: f64 = 10.0;
/// How many pieces are made next to the user's jobs before looking whether
/// they are over.
const GENTLE_PIECES: u32 = 10;
/// The user is waiting for these, unlike the rest of a run.
const URGENT_PIECES: u32 = 2;
/// Where the user is going is left to the encoder when it is this close.
const SOON: u32 = 3;
/// Generous for 540p.
const BYTES_PER_SECOND: f64 = 190_000.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Plan {
    version: u32,
    /// Frames per second.
    rate: (u32, u32),
    frames_per_second: u32,
    /// Seconds.
    duration: f64,
    has_sound: bool,
    portrait: bool,
    /// An estimate until the end is reached.
    pieces: u32,
}

/// What the window needs to play it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LightStatus {
    pub dir: String,
    pub mime: &'static str,
    pub duration: f64,
    pub piece_seconds: f64,
    pub time_offset: f64,
    pub pieces: u32,
    /// Pieces that can be played, as `[first, one past the last]`.
    pub ready: Vec<(u32, u32)>,
    /// Pieces that start with a header of their own.
    pub headers: Vec<u32>,
}

/// What else decides how it is made.
pub struct Conditions<'a> {
    pub encoders: &'a EncoderGate,
    /// Asked once, and only if something has to be made.
    pub backends: &'a dyn Fn() -> Vec<VideoBackendCapability>,
    /// The video is no longer on screen, or the user cancelled.
    pub stop: &'a dyn Fn() -> bool,
    /// Piece the user is waiting for.
    pub wanted: &'a dyn Fn() -> Option<u32>,
    pub has_room: &'a dyn Fn() -> bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum LightError {
    Cancelled,
    NoSpace,
    Failed(String),
}

pub struct LightVersion {
    dir: PathBuf,
    plan: Plan,
}

impl LightVersion {
    /// Goes on with what an earlier one left in `dir`, if it is of use.
    pub fn open(dir: PathBuf, source: &Source) -> Result<Self, String> {
        let plan = Plan::new(source);
        let stored = fs::read(dir.join(PLAN_FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Plan>(&bytes).ok())
            .filter(|stored| stored.matches(&plan));
        if let Some(plan) = stored {
            super::cache::mark_used(&dir.join(PLAN_FILE));
            return Ok(Self { dir, plan });
        }
        if dir.exists() {
            fs::remove_dir_all(&dir).map_err(|error| error.to_string())?;
        }
        fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
        let light = Self { dir, plan };
        light.save()?;
        Ok(light)
    }

    fn save(&self) -> Result<(), String> {
        let content = serde_json::to_vec(&self.plan).map_err(|error| error.to_string())?;
        crate::storage::json::write_atomically(&self.dir.join(PLAN_FILE), &content)
    }

    pub fn expected_bytes(&self) -> u64 {
        let missing: u32 = gaps(&self.ready(), self.plan.pieces)
            .iter()
            .map(|(start, end)| end - start)
            .sum();
        (f64::from(missing) * self.plan.piece_seconds() * BYTES_PER_SECOND) as u64
    }

    pub fn is_complete(&self) -> bool {
        self.ready() == [(0, self.plan.pieces)]
    }

    pub fn status(&self) -> LightStatus {
        let mut headers: Vec<u32> = self
            .names()
            .iter()
            .filter_map(|name| {
                name.strip_prefix("init_")?
                    .strip_suffix(".mp4")?
                    .parse()
                    .ok()
            })
            .collect();
        headers.sort_unstable();
        LightStatus {
            dir: self.dir.to_string_lossy().into_owned(),
            mime: if self.plan.has_sound {
                r#"video/mp4; codecs="avc1.64001f,mp4a.40.2""#
            } else {
                r#"video/mp4; codecs="avc1.64001f""#
            },
            duration: self.plan.duration,
            piece_seconds: self.plan.piece_seconds(),
            time_offset: TIME_OFFSET,
            pieces: self.plan.pieces,
            ready: self.ready(),
            headers,
        }
    }

    fn names(&self) -> Vec<String> {
        fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .collect()
    }

    fn ready(&self) -> Vec<(u32, u32)> {
        let pieces = self
            .names()
            .iter()
            .filter_map(|name| name.strip_suffix(".m4s")?.parse().ok())
            .collect();
        ranges(pieces)
    }

    /// Makes every piece that is missing. `on_piece` is called after each one.
    pub fn make(
        &mut self,
        tools: &FfmpegTools,
        source: &Path,
        conditions: &Conditions<'_>,
        on_piece: &mut dyn FnMut(&LightStatus),
    ) -> Result<(), LightError> {
        let mut backends = None;
        let mut gpu_works = true;
        loop {
            let ready = self.ready();
            let gaps = gaps(&ready, self.plan.pieces);
            let Some(gap) = next_gap(&gaps, (conditions.wanted)()) else {
                return Ok(());
            };
            if !(conditions.has_room)() {
                return Err(LightError::NoSpace);
            }
            let Some(reading) = Reading::start(source, conditions.stop) else {
                return Err(LightError::Cancelled);
            };
            // It was moved or deleted while this waited.
            if !source.exists() {
                return Err(LightError::Cancelled);
            }

            let capabilities = backends.get_or_insert_with(conditions.backends);
            let loan = if gpu_works && !capabilities.is_empty() {
                conditions.encoders.borrow_gpu()
            } else {
                None
            };
            let gentle = conditions.encoders.has_jobs();
            let known: &[VideoBackendCapability] = if loan.is_some() { capabilities } else { &[] };
            let attempt = self.plan.encoding(known).map_err(LightError::Failed)?;
            let turn = Run {
                gap: if gentle {
                    (gap.0, gap.1.min(gap.0 + GENTLE_PIECES))
                } else {
                    gap
                },
                on_gpu: attempt.backend.is_hardware(),
                loan: loan.filter(|_| attempt.backend.is_hardware()),
                gentle,
            };

            let result = self.run(
                tools, source, &attempt, &turn, &reading, conditions, on_piece,
            );
            drop(reading);
            let made = ranges_within(&self.ready(), turn.gap);
            match result {
                Err(error) if error == CANCELLED => {
                    if (conditions.stop)() {
                        return Err(LightError::Cancelled);
                    }
                }
                Err(_) if !source.exists() => return Err(LightError::Cancelled),
                Err(_) if !(conditions.has_room)() => return Err(LightError::NoSpace),
                Err(_) if turn.on_gpu => gpu_works = false,
                Err(error) => return Err(LightError::Failed(error)),
                Ok(()) if made == turn.gap.1 - turn.gap.0 => {}
                // The picture ends before the sound does, or before the file
                // claimed.
                Ok(()) if turn.gap.1 == self.plan.pieces => {
                    self.plan.pieces = turn.gap.0 + made;
                    if self.plan.pieces == 0 {
                        return Err(LightError::Failed("The video has no frames.".into()));
                    }
                    let _ = self.save();
                    on_piece(&self.status());
                }
                Ok(()) => {
                    return Err(LightError::Failed(format!(
                        "ffmpeg skipped part of the video after {}.",
                        turn.gap.0 + made
                    )))
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn run(
        &self,
        tools: &FfmpegTools,
        source: &Path,
        attempt: &VideoEncodeAttempt,
        turn: &Run<'_>,
        reading: &Reading,
        conditions: &Conditions<'_>,
        on_piece: &mut dyn FnMut(&LightStatus),
    ) -> Result<(), String> {
        for name in self.names().iter().filter(|name| name.ends_with(".tmp")) {
            let _ = fs::remove_file(self.dir.join(name));
        }
        let mut command = if turn.gentle {
            background_ffmpeg(tools)
        } else {
            prompt_ffmpeg(tools)
        };
        self.plan.arguments(&mut command, source, attempt, turn);
        command.current_dir(&self.dir);

        let next = Cell::new(turn.gap.0);
        let stop = || {
            (conditions.stop)()
                || reading.must_stop()
                // A job has just started: leave the GPU, or most of the CPU.
                || (!turn.gentle && conditions.encoders.has_jobs())
                || (conditions.wanted)().is_some_and(|wanted| {
                    let on_its_way = (next.get()..=next.get() + SOON).contains(&wanted);
                    !on_its_way && !self.has(wanted) && wanted < self.plan.pieces
                })
        };
        let mut look = || {
            let before = next.get();
            while self.has(next.get()) && next.get() < turn.gap.1 {
                next.set(next.get() + 1);
            }
            if next.get() > before {
                on_piece(&self.status());
            }
        };
        let mut urgent = !turn.gentle;
        let mut on_tick = |ffmpeg: &Child| {
            look();
            if urgent && next.get() >= turn.gap.0 + URGENT_PIECES {
                urgent = false;
                give_way(ffmpeg);
            }
        };
        let result = run(command, &stop, &mut on_tick, &mut |_| {});
        look();
        result
    }

    fn has(&self, piece: u32) -> bool {
        self.dir.join(format!("{piece:05}.m4s")).is_file()
    }
}

/// One ffmpeg: which pieces it makes and with what.
struct Run<'a> {
    gap: (u32, u32),
    on_gpu: bool,
    gentle: bool,
    /// Given back when the run is over.
    #[allow(dead_code)]
    loan: Option<GpuLoan<'a>>,
}

impl Plan {
    fn new(source: &Source) -> Self {
        let (frames, seconds) = source.rate;
        let rate = f64::from(frames) / f64::from(seconds);
        let mut plan = Self {
            version: PLAN_VERSION,
            rate: source.rate,
            frames_per_second: rate.round().max(1.0) as u32,
            duration: source.duration,
            has_sound: source.sound.is_some(),
            portrait: source.portrait,
            pieces: 0,
        };
        // Less than half a frame more is rounding.
        let end = source.duration - 0.5 / rate;
        plan.pieces = (end / plan.piece_seconds()).ceil().max(1.0) as u32;
        plan
    }

    fn matches(&self, other: &Self) -> bool {
        let same_shape = Self {
            pieces: other.pieces,
            ..self.clone()
        };
        same_shape == *other
    }

    /// A whole number of frames: pieces made at different times fit together.
    fn piece_seconds(&self) -> f64 {
        let frames = f64::from(self.frames_per_second * KEYFRAMES_PER_PIECE);
        frames * f64::from(self.rate.1) / f64::from(self.rate.0)
    }

    fn encoding(&self, backends: &[VideoBackendCapability]) -> Result<VideoEncodeAttempt, String> {
        let settings = VideoSettings {
            codec: VideoCodec::H264,
            crf: 27,
            speed_preset: "veryfast".into(),
            max_height: Some(if self.portrait { 960 } else { 540 }),
            max_fps: None,
            audio: if self.has_sound {
                AudioMode::Aac
            } else {
                AudioMode::Drop
            },
            audio_bitrate_kbps: 96,
            faststart: false,
            keep_metadata: false,
            hardware_acceleration: HardwareAcceleration::Auto,
        };
        let plan = resolve_video_encoding(&settings, backends)?;
        let first = plan.attempts.into_iter().next();
        first.ok_or_else(|| "There is no way to encode H.264.".into())
    }

    fn arguments(
        &self,
        command: &mut Command,
        source: &Path,
        attempt: &VideoEncodeAttempt,
        turn: &Run<'_>,
    ) {
        let piece = self.piece_seconds();
        let frame = f64::from(self.rate.1) / f64::from(self.rate.0);
        let start = f64::from(turn.gap.0) * piece;
        // A little before the frame: rounding must not skip it.
        let seek = (start - frame / 4.0).max(0.0);
        let length = f64::from(turn.gap.1 - turn.gap.0) * piece - frame / 4.0;
        let keyframes = self.frames_per_second.to_string();
        let rate = format!("{}/{}", self.rate.0, self.rate.1);

        command.args(["-v", "error", "-nostdin", "-y"]);
        if turn.gentle {
            command.args(["-threads", "1"]);
        }
        command.args(&attempt.input_flags);
        if turn.on_gpu && attempt.backend != VideoBackend::Vaapi {
            command.args(["-hwaccel", "auto"]);
        }
        command
            .args(["-ss", &format!("{seek:.6}"), "-i"])
            .arg(source)
            .args(["-t", &format!("{length:.6}")])
            .args(&attempt.output_flags)
            .args(["-fps_mode", "cfr", "-r", &rate, "-bf", "0"])
            .args(["-g", &keyframes])
            .args([
                "-force_key_frames",
                &format!("expr:not(mod(n,{keyframes}))"),
            ]);
        if attempt.backend == VideoBackend::Nvidia {
            command.args(["-forced-idr", "1"]);
        }
        if !turn.on_gpu {
            // Half the processors when there is nothing else to do.
            let threads = match std::thread::available_parallelism() {
                _ if turn.gentle => 1,
                Ok(all) => (all.get() / 2).max(1),
                Err(_) => 1,
            };
            command.args(["-threads", &threads.to_string()]);
        }
        if self.has_sound {
            // Only the first track plays, and the player expects one shape.
            command.args(["-map", "-0:a", "-map", "0:a:0", "-ac", "2", "-ar", "48000"]);
        }
        command
            .args(["-sn", "-dn"])
            .args(["-output_ts_offset", &format!("{:.6}", TIME_OFFSET + start)])
            .args(["-f", "hls", "-hls_playlist_type", "event"])
            .args(["-hls_time", &format!("{:.6}", piece - frame / 2.0)])
            .args(["-hls_segment_type", "fmp4", "-hls_flags", "temp_file"])
            .args(["-start_number", &turn.gap.0.to_string()])
            .arg("-hls_fmp4_init_filename")
            .arg(format!("init_{:05}.mp4", turn.gap.0))
            .args(["-hls_segment_filename", "%05d.m4s", "pieces.m3u8"]);
    }
}

fn ranges(mut pieces: Vec<u32>) -> Vec<(u32, u32)> {
    pieces.sort_unstable();
    let mut ranges: Vec<(u32, u32)> = Vec::new();
    for piece in pieces {
        match ranges.last_mut() {
            Some((_, end)) if *end == piece => *end += 1,
            _ => ranges.push((piece, piece + 1)),
        }
    }
    ranges
}

fn ranges_within(ranges: &[(u32, u32)], (start, end): (u32, u32)) -> u32 {
    ranges
        .iter()
        .map(|range| range.1.min(end).saturating_sub(range.0.max(start)))
        .sum()
}

fn gaps(ready: &[(u32, u32)], pieces: u32) -> Vec<(u32, u32)> {
    let mut gaps = Vec::new();
    let mut from = 0;
    for &(start, end) in ready {
        if start.min(pieces) > from {
            gaps.push((from, start.min(pieces)));
        }
        from = from.max(end);
    }
    if from < pieces {
        gaps.push((from, pieces));
    }
    gaps
}

/// From where the user is, on; and then what was skipped.
fn next_gap(gaps: &[(u32, u32)], wanted: Option<u32>) -> Option<(u32, u32)> {
    let wanted = wanted.unwrap_or(0);
    gaps.iter()
        .find(|(_, end)| *end > wanted)
        .map(|&(start, end)| (start.max(wanted), end))
        .or_else(|| gaps.first().copied())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_user_waits_for_is_made_first() {
        let ready = ranges(vec![5, 0, 1, 6]);
        assert_eq!(ready, [(0, 2), (5, 7)]);
        let missing = gaps(&ready, 10);
        assert_eq!(missing, [(2, 5), (7, 10)]);
        assert_eq!(next_gap(&missing, None), Some((2, 5)));
        assert_eq!(next_gap(&missing, Some(4)), Some((4, 5)));
        assert_eq!(next_gap(&missing, Some(5)), Some((7, 10)));
        assert_eq!(next_gap(&missing[..1], Some(8)), Some((2, 5)));
        assert_eq!(next_gap(&[], Some(8)), None);
        assert_eq!(ranges_within(&ready, (1, 6)), 2);
    }

    #[test]
    fn pieces_hold_whole_frames_at_any_rate() {
        for rate in [(30_000, 1001), (24_000, 1001), (25, 1), (60, 1), (1, 1)] {
            let plan = Plan::new(&Source {
                duration: 7200.0,
                codec: "hevc".into(),
                pixels: "yuv420p".into(),
                rate,
                portrait: false,
                sound: None,
            });
            let frames = plan.piece_seconds() * f64::from(rate.0) / f64::from(rate.1);
            assert!((frames - frames.round()).abs() < 1e-9, "{rate:?}");
            assert!((3.9..4.1).contains(&plan.piece_seconds()), "{rate:?}");
            assert_eq!(
                plan.pieces,
                (7200.0 / plan.piece_seconds()).ceil() as u32,
                "{rate:?}"
            );
        }
    }
}

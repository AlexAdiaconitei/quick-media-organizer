//! Small frames spread over a video, for the timeline.

use super::process::{prompt_ffmpeg, run};
use crate::readers::Reading;
use crate::video::{FfmpegTools, CANCELLED};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const FRAMES: u32 = 40;
/// Closer than this they would look the same.
const MIN_STEP: f64 = 0.25;
/// Seeking takes the disk, and decoding the processor: more at once are not
/// faster.
const WORKERS: usize = 3;
/// With frames this far apart, the closest keyframe is close enough. It saves
/// decoding everything between both.
const KEYFRAMES_ONLY_FROM: f64 = 20.0;
const HEIGHT: u32 = 96;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StripFrame {
    pub at_ms: u64,
    /// Missing until it has been made.
    pub file: Option<String>,
}

pub struct Strip {
    dir: PathBuf,
    step: f64,
    times: Vec<f64>,
}

impl Strip {
    pub fn new(dir: PathBuf, duration: f64) -> Self {
        let count = ((duration / MIN_STEP) as u32).clamp(1, FRAMES);
        let step = duration / f64::from(count);
        Self {
            dir,
            step,
            times: (0..count).map(|i| (f64::from(i) + 0.5) * step).collect(),
        }
    }

    fn file(&self, index: usize) -> PathBuf {
        self.dir.join(format!("{index:02}.jpg"))
    }

    pub fn frames(&self) -> Vec<StripFrame> {
        let frame = |(index, time): (usize, &f64)| {
            let file = self.file(index);
            StripFrame {
                at_ms: (time * 1000.0).round() as u64,
                file: file.is_file().then(|| file.to_string_lossy().into_owned()),
            }
        };
        self.times.iter().enumerate().map(frame).collect()
    }

    /// Makes what is missing, spread over the whole video from the start. A
    /// frame that cannot be read is left out.
    pub fn make(
        &self,
        tools: &FfmpegTools,
        source: &Path,
        stop: &(dyn Fn() -> bool + Sync),
        on_frame: &(dyn Fn(usize, &Path) + Sync),
    ) -> Result<(), String> {
        fs::create_dir_all(&self.dir).map_err(|error| error.to_string())?;
        let mut missing: Vec<usize> = (0..self.times.len())
            .filter(|&index| !self.file(index).is_file())
            .collect();
        missing.sort_by_key(|index| std::cmp::Reverse(index.trailing_zeros().min(4)));

        let next = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..WORKERS {
                scope.spawn(|| {
                    while let Some(&index) = missing.get(next.fetch_add(1, Ordering::Relaxed)) {
                        match self.make_one(tools, source, index, stop) {
                            Ok(()) => on_frame(index, &self.file(index)),
                            Err(error) if error == CANCELLED => return,
                            Err(error) => eprintln!("[QMO] Frame {index} of the strip: {error}"),
                        }
                    }
                });
            }
        });
        Ok(())
    }

    fn make_one(
        &self,
        tools: &FfmpegTools,
        source: &Path,
        index: usize,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), String> {
        let grab = Grab {
            at: self.times[index],
            height: HEIGHT,
            keyframes_only: self.step >= KEYFRAMES_ONLY_FROM,
        };
        grab.save(tools, source, &self.file(index), stop)
    }
}

/// A single frame, scaled down to `height`.
pub fn one_frame(
    tools: &FfmpegTools,
    source: &Path,
    at: f64,
    height: u32,
    output: &Path,
    stop: &dyn Fn() -> bool,
) -> Result<(), String> {
    let grab = Grab {
        at,
        height,
        keyframes_only: false,
    };
    grab.save(tools, source, output, stop)
}

struct Grab {
    at: f64,
    height: u32,
    keyframes_only: bool,
}

impl Grab {
    fn save(
        &self,
        tools: &FfmpegTools,
        source: &Path,
        output: &Path,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), String> {
        if let Some(parent) = output.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let partial = output.with_extension("part");
        loop {
            let reading = Reading::start(source, stop).ok_or(CANCELLED)?;
            if !source.exists() {
                return Err(CANCELLED.into());
            }
            let mut command = prompt_ffmpeg(tools);
            command.args(["-v", "error", "-nostdin", "-y", "-threads", "1"]);
            if self.keyframes_only {
                command.args(["-noaccurate_seek", "-skip_frame", "nokey"]);
            }
            command
                .args(["-ss", &format!("{:.3}", self.at), "-i"])
                .arg(source)
                .args(["-map", "0:V:0", "-frames:v", "1"])
                .args(["-vf", &format!("scale=-2:'min({},ih)'", self.height)])
                .args(["-q:v", "5", "-pix_fmt", "yuvj420p", "-f", "mjpeg"])
                .arg(&partial);
            let result = run(
                command,
                &|| stop() || reading.must_stop(),
                &mut || {},
                &mut |_| {},
            );
            drop(reading);
            match result {
                Err(error) if error == CANCELLED && !stop() => continue,
                Err(error) => {
                    let _ = fs::remove_file(&partial);
                    return Err(error);
                }
                // ffmpeg does not mind if there was no frame to write.
                Ok(()) => return fs::rename(&partial, output).map_err(|error| error.to_string()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_videos_get_forty_frames_and_short_ones_fewer() {
        let times = |duration| Strip::new(PathBuf::new(), duration).times;
        let long = times(7200.0);
        assert_eq!((long.len(), long[0], long[39]), (40, 90.0, 7110.0));
        assert_eq!(times(1.0).len(), 4);
        assert_eq!(times(0.1), [0.05]);
    }
}

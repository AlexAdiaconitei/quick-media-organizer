//! How loud a video is over time.

use super::process::{background_ffmpeg, run};
use crate::readers::Reading;
use crate::video::{FfmpegTools, CANCELLED};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

const SAMPLE_RATE: u32 = 4000;
const PEAKS_PER_SECOND: f64 = 20.0;
/// Enough to look closely at a long video without sending megabytes.
const MAX_PEAKS: f64 = 36_000.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Waveform {
    /// How long each peak lasts.
    pub peak_ms: f64,
    /// From 0 to 255. Empty when there is no sound.
    pub peaks: Vec<u8>,
}

impl Waveform {
    pub fn silent() -> Self {
        Self {
            peak_ms: 0.0,
            peaks: Vec::new(),
        }
    }

    pub fn load(file: &Path) -> Option<Self> {
        let waveform = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
        super::cache::mark_used(file);
        Some(waveform)
    }

    pub fn save(&self, file: &Path) -> Result<(), String> {
        let content = serde_json::to_vec(self).map_err(|error| error.to_string())?;
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        crate::storage::json::write_atomically(file, &content)
    }

    pub fn measure(
        tools: &FfmpegTools,
        source: &Path,
        duration: f64,
        stop: &dyn Fn() -> bool,
    ) -> Result<Self, String> {
        let per_second = PEAKS_PER_SECOND.min(MAX_PEAKS / duration);
        let samples = (f64::from(SAMPLE_RATE) / per_second).round().max(1.0) as usize;
        loop {
            let reading = Reading::start(source, stop).ok_or(CANCELLED)?;
            if !source.exists() {
                return Err(CANCELLED.into());
            }
            let mut command = background_ffmpeg(tools);
            command
                .args(["-v", "error", "-nostdin", "-threads", "1", "-vn", "-i"])
                .arg(source)
                // Sound that starts late, or has holes, stays on its time.
                .args(["-map", "0:a:0", "-af", "aresample=async=1:first_pts=0"])
                .args(["-ac", "1", "-ar", &SAMPLE_RATE.to_string()])
                .args(["-f", "s16le", "-"]);
            let mut meter = Meter::new(samples);
            let result = run(
                command,
                &|| stop() || reading.must_stop(),
                &mut |_| {},
                &mut |bytes| meter.add(bytes),
            );
            drop(reading);
            match result {
                Err(error) if error == CANCELLED && !stop() => continue,
                Err(error) => return Err(error),
                Ok(()) => {
                    return Ok(Self {
                        peak_ms: samples as f64 * 1000.0 / f64::from(SAMPLE_RATE),
                        peaks: meter.finish(),
                    })
                }
            }
        }
    }
}

/// Keeps the loudest of every so many samples.
struct Meter {
    samples: usize,
    seen: usize,
    loudest: u16,
    /// First half of a sample that arrived split.
    half: Option<u8>,
    peaks: Vec<u8>,
}

impl Meter {
    fn new(samples: usize) -> Self {
        Self {
            samples,
            seen: 0,
            loudest: 0,
            half: None,
            peaks: Vec::new(),
        }
    }

    fn add(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            let Some(low) = self.half.take() else {
                self.half = Some(byte);
                continue;
            };
            let level = i16::from_le_bytes([low, byte]).unsigned_abs();
            self.loudest = self.loudest.max(level);
            self.seen += 1;
            if self.seen == self.samples {
                self.close();
            }
        }
    }

    fn close(&mut self) {
        self.peaks.push((self.loudest >> 7).min(255) as u8);
        self.seen = 0;
        self.loudest = 0;
    }

    fn finish(mut self) -> Vec<u8> {
        if self.seen > 0 {
            self.close();
        }
        self.peaks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_peak_is_the_loudest_of_its_stretch_however_the_bytes_arrive() {
        let bytes: Vec<u8> = [0i16, -200, 100, i16::MIN, 5]
            .iter()
            .flat_map(|sample| sample.to_le_bytes())
            .collect();
        for size in 1..=bytes.len() {
            let mut meter = Meter::new(2);
            bytes.chunks(size).for_each(|chunk| meter.add(chunk));
            assert_eq!(meter.finish(), [1, 255, 0]);
        }
    }
}

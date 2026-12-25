//! The same video in a container the webview opens. Nothing is re-encoded but
//! the sound, when it is of a kind that would not be heard.

use super::process::{prompt_ffmpeg, run};
use super::source::Source;
use crate::readers::Reading;
use crate::video::{FfmpegTools, CANCELLED};
use std::fs;
use std::path::Path;

/// The final name means "finished": an interrupted copy must not leave a
/// truncated file that later looks like a good one.
pub fn copy_to_mp4(
    tools: &FfmpegTools,
    source: &Path,
    info: &Source,
    output: &Path,
    stop: &dyn Fn() -> bool,
    on_progress: &mut dyn FnMut(f64),
) -> Result<(), String> {
    let partial = output.with_extension("part.mp4");
    let size = fs::metadata(source)
        .map_err(|error| error.to_string())?
        .len()
        .max(1);
    loop {
        let reading = Reading::start(source, stop).ok_or(CANCELLED)?;
        let mut command = prompt_ffmpeg(tools);
        command.args(["-v", "error", "-nostdin", "-y", "-i"]);
        command
            .arg(source)
            .args(["-map", "0:V:0", "-map", "0:a:0?"]);
        command.args(["-c:v", "copy", "-map_metadata", "-1"]);
        if info.codec == "hevc" {
            command.args(["-tag:v", "hvc1"]);
        }
        command.args(["-c:a", if info.sound_plays() { "copy" } else { "aac" }]);
        command.args(["-f", "mp4"]).arg(&partial);

        let written = run(
            command,
            &|| stop() || reading.must_stop(),
            &mut |_| {
                let written = fs::metadata(&partial).map_or(0, |meta| meta.len());
                on_progress((written as f64 / size as f64).min(0.99));
            },
            &mut |_| {},
        );
        drop(reading);
        let result =
            written.and_then(|()| fs::rename(&partial, output).map_err(|error| error.to_string()));
        if result.is_err() {
            let _ = fs::remove_file(&partial);
        }
        match result {
            // Only made to step aside: the file is still wanted.
            Err(error) if error == CANCELLED && !stop() && source.exists() => {}
            Err(_) if !source.exists() => return Err(CANCELLED.into()),
            result => return result,
        }
    }
}

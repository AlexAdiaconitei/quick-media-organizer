//! ffmpeg in the background, gone as soon as nobody wants what it makes.

use crate::child::end_with_app;
use crate::video::{FfmpegTools, CANCELLED};
use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{sync_channel, RecvTimeoutError};
use std::time::Duration;

/// How long ffmpeg may outlive the video it was started for.
const POLL: Duration = Duration::from_millis(40);

#[cfg(windows)]
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
#[cfg(not(windows))]
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0;

/// For long work: it gives way to everything else on the computer.
pub fn background_ffmpeg(tools: &FfmpegTools) -> Command {
    ffmpeg(tools, BELOW_NORMAL_PRIORITY_CLASS)
}

/// What is left of `child`'s work is not urgent any more.
#[cfg(windows)]
pub fn give_way(child: &Child) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Threading::SetPriorityClass;

    // SAFETY: `child` keeps its handle open. If it fails, or ffmpeg has just
    // finished, nothing is lost.
    unsafe { SetPriorityClass(child.as_raw_handle() as _, BELOW_NORMAL_PRIORITY_CLASS) };
}

#[cfg(not(windows))]
pub fn give_way(_: &Child) {}

/// For light work that someone is waiting to see. With low priority, it would
/// not even start while something else keeps every core busy.
pub fn prompt_ffmpeg(tools: &FfmpegTools) -> Command {
    ffmpeg(tools, 0)
}

#[cfg_attr(not(windows), allow(unused_mut, unused_variables))]
fn ffmpeg(tools: &FfmpegTools, priority: u32) -> Command {
    let mut command = Command::new(tools.ffmpeg_path());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW | priority);
    }
    command
}

/// Runs `command` to the end, or until `stop`: then the error is [`CANCELLED`].
/// `on_tick` is called several times per second, and `on_output` with what it
/// prints.
pub fn run(
    mut command: Command,
    stop: &dyn Fn() -> bool,
    on_tick: &mut dyn FnMut(&Child),
    on_output: &mut dyn FnMut(&[u8]),
) -> Result<(), String> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Failed to run ffmpeg: {error}"))?;
    end_with_app(&child);

    // Both pipes are drained on their own threads: a full one stops ffmpeg.
    let stderr = child.stderr.take();
    let errors = std::thread::spawn(move || {
        let mut last = std::collections::VecDeque::new();
        for line in stderr
            .into_iter()
            .flat_map(|pipe| BufReader::new(pipe).split(b'\n').map_while(Result::ok))
        {
            last.push_back(String::from_utf8_lossy(&line).trim().to_string());
            if last.len() > 20 {
                last.pop_front();
            }
        }
        Vec::from(last).join("\n")
    });
    let stdout = child.stdout.take();
    let (sender, output) = sync_channel::<Vec<u8>>(16);
    let reader = std::thread::spawn(move || {
        let Some(mut stdout) = stdout else { return };
        let mut buffer = vec![0; 64 * 1024];
        while let Ok(read @ 1..) = stdout.read(&mut buffer) {
            if sender.send(buffer[..read].to_vec()).is_err() {
                break;
            }
        }
    });

    let mut printing = true;
    let status = loop {
        if stop() {
            let _ = child.kill();
            let _ = child.wait();
            drop(output);
            let _ = reader.join();
            let _ = errors.join();
            return Err(CANCELLED.into());
        }
        if printing {
            match output.recv_timeout(POLL) {
                Ok(bytes) => {
                    on_output(&bytes);
                    continue;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => printing = false,
            }
        } else {
            std::thread::sleep(POLL);
        }
        on_tick(&child);
        // Not before its output has been read to the end.
        if !printing {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {}
                Err(error) => {
                    let _ = child.kill();
                    return Err(format!("Failed to poll ffmpeg: {error}"));
                }
            }
        }
    };
    let _ = reader.join();
    let errors = errors.join().unwrap_or_default();
    if status.success() {
        Ok(())
    } else {
        Err(format!("ffmpeg failed: {errors}"))
    }
}

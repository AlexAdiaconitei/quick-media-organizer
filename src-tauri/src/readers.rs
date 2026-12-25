//! Background readers of the user's files that step aside.
//!
//! On Windows a file that ffmpeg has open cannot be renamed. Previews read the
//! very video the user is about to rename or delete, so whoever moves a file
//! holds it first: readers stop, and go on afterwards if it is still there.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Readers look at this several times as often. Past it, the move goes ahead
/// and the system decides.
const PATIENCE: Duration = Duration::from_secs(3);
const POLL: Duration = Duration::from_millis(50);

#[derive(Default)]
struct Usage {
    readers: usize,
    holds: usize,
}

static FILES: Mutex<Option<HashMap<PathBuf, Usage>>> = Mutex::new(None);
static CHANGED: Condvar = Condvar::new();

fn files() -> MutexGuard<'static, Option<HashMap<PathBuf, Usage>>> {
    FILES.lock().unwrap_or_else(PoisonError::into_inner)
}

fn usage_of<T>(path: &Path, act: impl FnOnce(&mut Usage) -> T) -> T {
    let mut files = files();
    let files = files.get_or_insert_with(HashMap::new);
    let usage = files.entry(path.to_path_buf()).or_default();
    let result = act(usage);
    if usage.readers == 0 && usage.holds == 0 {
        files.remove(path);
    }
    result
}

fn identify(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// The file is being read until this is dropped.
#[must_use]
pub struct Reading(PathBuf);

impl Reading {
    /// Waits while someone holds the file. `None` if `stop` says so first.
    pub fn start(path: &Path, stop: &dyn Fn() -> bool) -> Option<Self> {
        let path = identify(path);
        loop {
            if stop() {
                return None;
            }
            let started = usage_of(&path, |usage| {
                let free = usage.holds == 0;
                usage.readers += usize::from(free);
                free
            });
            if started {
                return Some(Self(path));
            }
            std::thread::sleep(POLL);
        }
    }

    /// Someone wants to move the file: stop and drop this.
    pub fn must_stop(&self) -> bool {
        usage_of(&self.0, |usage| usage.holds > 0)
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        usage_of(&self.0, |usage| usage.readers -= 1);
        CHANGED.notify_all();
    }
}

/// Nobody in the background reads the file until this is dropped.
#[must_use]
pub struct Hold(PathBuf);

/// Returns once the readers have stopped.
pub fn hold(path: &Path) -> Hold {
    let path = identify(path);
    usage_of(&path, |usage| usage.holds += 1);
    let hold = Hold(path);
    let deadline = Instant::now() + PATIENCE;
    let mut files = files();
    while files
        .as_ref()
        .and_then(|files| files.get(&hold.0))
        .is_some_and(|usage| usage.readers > 0)
    {
        let Some(left) = deadline.checked_duration_since(Instant::now()) else {
            break;
        };
        files = CHANGED
            .wait_timeout(files, left)
            .unwrap_or_else(PoisonError::into_inner)
            .0;
    }
    drop(files);
    hold
}

impl Drop for Hold {
    fn drop(&mut self) {
        usage_of(&self.0, |usage| usage.holds -= 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    #[test]
    fn a_hold_waits_for_the_reader_and_keeps_others_out() {
        let path = std::env::temp_dir().join("qmo-readers-test.mp4");
        let reading = Reading::start(&path, &|| false).unwrap();
        assert!(!reading.must_stop());
        let stopped = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stopped);
        let reader = std::thread::spawn(move || {
            while !reading.must_stop() {
                std::thread::sleep(Duration::from_millis(5));
            }
            flag.store(true, Ordering::SeqCst);
        });

        let held = hold(&path);
        assert!(stopped.load(Ordering::SeqCst));
        reader.join().unwrap();

        let deadline = Instant::now() + Duration::from_millis(120);
        assert!(Reading::start(&path, &|| Instant::now() > deadline).is_none());
        drop(held);
        assert!(Reading::start(&path, &|| false).is_some());
    }
}

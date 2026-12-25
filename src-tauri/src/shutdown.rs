//! Closing the window without losing the last moments of work.

use crate::state::SharedState;
use crate::storage::Storage;
use std::sync::{Arc, Mutex, PoisonError, TryLockError};
use std::time::{Duration, Instant};
use tauri::{CloseRequestApi, Manager, Runtime, Window};

/// For an action that is moving files to finish and be recorded.
const ACTION_WAIT: Duration = Duration::from_secs(10);
/// Leaving halfway through it would lose the way to undo it.
const ACTION_RUNNING: &str = "storage.closeActionRunning";

/// For closing to be done, action included. Past this, something is stuck and
/// the user can leave anyway.
const STUCK_AFTER: Duration = Duration::from_secs(15);
/// How long a warning counts: closing again within it leaves without saving.
/// Later on the user is no longer thinking of it, and gets another one.
const WARNING_LASTS: Duration = Duration::from_secs(60);

/// How far closing the window has got.
#[derive(Default)]
pub struct Closing(Mutex<Progress>);

#[derive(Default)]
struct Progress {
    saving_since: Option<Instant>,
    warned_at: Option<Instant>,
}

#[derive(Debug, PartialEq, Eq)]
enum Step {
    Save,
    /// It is already on its way: an impatient second click.
    KeepWaiting,
    Leave,
}

impl Progress {
    fn ask(&mut self, now: Instant) -> Step {
        match self.saving_since {
            Some(since) if now - since < STUCK_AFTER => Step::KeepWaiting,
            Some(_) => Step::Leave,
            None => {
                self.saving_since = Some(now);
                Step::Save
            }
        }
    }

    /// Whether to leave although it could not be saved.
    fn failed(&mut self, now: Instant) -> bool {
        self.saving_since = None;
        let warned = self.warned_at.replace(now);
        warned.is_some_and(|at| now - at < WARNING_LASTS)
    }
}

impl Closing {
    fn progress(&self) -> std::sync::MutexGuard<'_, Progress> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub fn on_close_requested<R: Runtime>(window: &Window<R>, api: &CloseRequestApi) {
    let step = window.state::<Closing>().progress().ask(Instant::now());
    if step == Step::Leave {
        return;
    }
    api.prevent_close();
    if step == Step::KeepWaiting {
        return;
    }
    // Off the main thread: the state may be busy, and the window must not
    // freeze while it finishes.
    let window = window.clone();
    std::thread::spawn(move || {
        let storage = Arc::clone(&window.state::<Arc<Storage>>());
        match finish_and_save(&window.state::<SharedState>(), &storage, ACTION_WAIT) {
            Ok(()) => {
                let _ = window.destroy();
            }
            Err(error) => {
                if window.state::<Closing>().progress().failed(Instant::now()) {
                    let _ = window.destroy();
                    return;
                }
                let key = match error.as_str() {
                    ACTION_RUNNING => ACTION_RUNNING,
                    _ => "storage.closeSaveFailed",
                };
                storage.notices.add(key, &[("detail", error)]);
            }
        }
    });
}

fn finish_and_save(state: &SharedState, storage: &Storage, wait: Duration) -> Result<(), String> {
    let deadline = Instant::now() + wait;
    // Held while saving, so that no other action starts in between.
    let _guard = loop {
        match state.try_lock() {
            Ok(guard) => break Some(guard),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(TryLockError::WouldBlock) => return Err(ACTION_RUNNING.into()),
            // It died, and there is nothing to wait for.
            Err(TryLockError::Poisoned(_)) => break None,
        }
    };
    storage.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::AppState;
    use std::fs;

    #[test]
    fn leaving_without_saving_takes_a_recent_warning() {
        let mut progress = Progress::default();
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        assert_eq!(progress.ask(at(0)), Step::Save);
        assert_eq!(progress.ask(at(1)), Step::KeepWaiting);
        assert!(!progress.failed(at(2)));

        // Hours later it is a new attempt, that waits, saves and warns.
        assert_eq!(progress.ask(at(9000)), Step::Save);
        assert!(!progress.failed(at(9001)));

        assert_eq!(progress.ask(at(9010)), Step::Save);
        assert!(progress.failed(at(9011)));
        assert_eq!(progress.ask(at(9020)), Step::Save);
        assert_eq!(progress.ask(at(9036)), Step::Leave);
    }

    #[test]
    fn an_action_that_does_not_end_keeps_the_app_open() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::new(dir.path().to_path_buf());
        let storage = Arc::clone(&state.storage);
        let state = SharedState::new(state);
        let _action = state.lock().unwrap();
        let result = finish_and_save(&state, &storage, Duration::from_millis(50));
        assert_eq!(result.unwrap_err(), ACTION_RUNNING);
    }

    #[test]
    fn closing_waits_for_the_action_in_progress_and_saves_what_was_grouped() {
        let dir = tempfile::tempdir().unwrap();
        let album = dir.path().join("album");
        fs::create_dir(&album).unwrap();
        for name in ["a.jpg", "b.jpg"] {
            fs::write(album.join(name), name).unwrap();
        }
        let data = dir.path().join("data");
        let mut state = AppState::new(data.clone());
        state.open_folder(album.clone()).unwrap();
        let storage = Arc::clone(&state.storage);
        let state = Arc::new(SharedState::new(state));

        let busy = Arc::clone(&state);
        let (locked, is_locked) = std::sync::mpsc::channel();
        let action = std::thread::spawn(move || {
            let mut guard = busy.lock().unwrap();
            locked.send(()).unwrap();
            std::thread::sleep(Duration::from_millis(100));
            guard.skip(1).unwrap();
        });
        is_locked.recv().unwrap();
        finish_and_save(&state, &storage, ACTION_WAIT).unwrap();

        // The process would be gone here: nothing else gets to save.
        let mut reopened = AppState::new(data);
        reopened.open_folder(album).unwrap();
        assert_eq!(reopened.current_index, 1);
        action.join().unwrap();
    }
}

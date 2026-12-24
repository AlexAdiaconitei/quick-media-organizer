//! Closing the window without losing the last moments of work.

use crate::state::SharedState;
use crate::storage::Storage;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, TryLockError};
use std::time::{Duration, Instant};
use tauri::{CloseRequestApi, Manager, Runtime, Window};

/// For an action that is moving files to finish and be recorded.
const ACTION_WAIT: Duration = Duration::from_secs(10);

/// Set once the user asked to close: asking again closes no matter what.
#[derive(Default)]
pub struct Closing(AtomicBool);

pub fn on_close_requested<R: Runtime>(window: &Window<R>, api: &CloseRequestApi) {
    if window.state::<Closing>().0.swap(true, Ordering::SeqCst) {
        return;
    }
    api.prevent_close();
    // Off the main thread: the state may be busy, and the window must not
    // freeze while it finishes.
    let window = window.clone();
    std::thread::spawn(move || {
        let storage = Arc::clone(&window.state::<Arc<Storage>>());
        match finish_and_save(&window.state::<SharedState>(), &storage, ACTION_WAIT) {
            Ok(()) => {
                let _ = window.destroy();
            }
            Err(error) => storage
                .notices
                .add("storage.closeSaveFailed", &[("detail", error)]),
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
            Err(_) => break None,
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

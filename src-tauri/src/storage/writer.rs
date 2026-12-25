//! Saving the open session. Moving through the queue is grouped; anything that
//! moved a file is written before the command answers.

use super::registry::WorkspaceSummary;
use super::{Storage, WorkspaceId, UNKNOWN_WORKSPACE};
use crate::models::SessionData;
use std::sync::{Arc, MutexGuard, PoisonError};
use std::time::Duration;

const GROUPING: Duration = Duration::from_millis(300);
/// After a failure, e.g. a full disk, until it works again.
const RETRY: Duration = Duration::from_secs(5);

pub struct Snapshot {
    pub id: WorkspaceId,
    pub session: SessionData,
    pub summary: WorkspaceSummary,
}

#[derive(Default)]
pub(super) struct Queue {
    pending: Option<Snapshot>,
    timer_running: bool,
    /// The user already knows; say it once per breakdown.
    failing: bool,
}

impl Storage {
    /// Written within [`GROUPING`], together with whatever comes meanwhile.
    pub fn save_soon(self: &Arc<Self>, snapshot: Snapshot) {
        let mut queue = self.queue();
        queue.pending = Some(snapshot);
        self.start_timer(&mut queue, GROUPING);
    }

    /// Written before returning. A failure is a notice, not an error: the
    /// files were already moved and the action did happen. It is retried.
    /// Returns whether it is on disk.
    pub fn save_now(self: &Arc<Self>, snapshot: Snapshot) -> bool {
        let mut queue = self.queue();
        queue.pending = Some(snapshot);
        let written = self.write_pending(&mut queue).is_ok();
        if !written {
            self.start_timer(&mut queue, RETRY);
        }
        written
    }

    /// Writes what is waiting, if anything.
    pub fn flush(&self) -> Result<(), String> {
        self.write_pending(&mut self.queue())
    }

    /// Forgets what is waiting, for a workspace that is being removed.
    pub fn discard_pending(&self) {
        self.queue().pending = None;
    }

    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn start_timer(self: &Arc<Self>, queue: &mut Queue, mut wait: Duration) {
        if queue.timer_running {
            return;
        }
        queue.timer_running = true;
        // Weak: closing the app must not wait for a disk that stays full.
        let storage = Arc::downgrade(self);
        std::thread::spawn(move || loop {
            std::thread::sleep(wait);
            let Some(storage) = storage.upgrade() else {
                return;
            };
            let mut queue = storage.queue();
            if storage.write_pending(&mut queue).is_ok() {
                queue.timer_running = false;
                return;
            }
            wait = RETRY;
        });
    }

    fn write_pending(&self, queue: &mut Queue) -> Result<(), String> {
        let Some(snapshot) = &queue.pending else {
            return Ok(());
        };
        let written = self
            .write_session(&snapshot.id, &snapshot.session)
            .and_then(|_| {
                self.change_workspace(&snapshot.id, |workspace| {
                    workspace.summary = Some(snapshot.summary.clone());
                })
            });
        match written {
            // Another window took it off the list. The session itself is safe.
            Err(error) if error == UNKNOWN_WORKSPACE => {
                queue.pending = None;
                Ok(())
            }
            Ok(_) => {
                queue.pending = None;
                queue.failing = false;
                Ok(())
            }
            Err(error) => {
                if !queue.failing {
                    queue.failing = true;
                    self.report_failure(&error);
                }
                Err(super::SAVE_FAILED.into())
            }
        }
    }
}

impl Drop for Storage {
    fn drop(&mut self) {
        let _ = self.flush();
    }
}

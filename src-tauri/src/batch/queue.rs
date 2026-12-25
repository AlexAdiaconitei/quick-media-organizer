//! The queue of jobs: one at a time, in the order they were asked for.
//!
//! It only knows that a job is something to run and can be cancelled. What it
//! runs, and what follows, comes from [`super::desktop`].

use super::BatchJobStatus;
use crate::file_locks::ItemClaims;
use crate::storage::WorkspaceId;
use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Settled jobs are kept so the window can show how they went, but each one
/// holds a status per file: only the most recent few stay.
const MAX_SETTLED_JOBS: usize = 4;

/// A job and what the rest of the app shares with whoever runs it.
#[derive(Clone)]
pub struct Job {
    pub status: Arc<Mutex<BatchJobStatus>>,
    pub cancel: Arc<AtomicBool>,
    /// Files it keeps for itself.
    pub claims: Arc<ItemClaims>,
}

impl Job {
    pub fn new(status: BatchJobStatus, claims: ItemClaims) -> Self {
        Self {
            status: Arc::new(Mutex::new(status)),
            cancel: Arc::new(AtomicBool::new(false)),
            claims: Arc::new(claims),
        }
    }

    pub fn status(&self) -> MutexGuard<'_, BatchJobStatus> {
        self.status.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// For its disk: see [`BatchJobStatus::waiting_for`].
    pub fn is_waiting(&self) -> bool {
        self.status().waiting_for.is_some()
    }

    pub fn snapshot(&self) -> BatchJobStatus {
        self.status().clone()
    }
}

type Work = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct Jobs {
    all: Vec<(String, Job)>,
    waiting: VecDeque<(String, Work)>,
    /// A thread is going through `waiting`.
    working: bool,
    counter: u64,
}

#[derive(Clone, Default)]
pub struct JobQueue(Arc<Mutex<Jobs>>);

impl JobQueue {
    pub fn next_job_id(&self) -> String {
        let mut jobs = self.lock();
        loop {
            jobs.counter += 1;
            let now = chrono::Local::now().format("%Y%m%d%H%M%S");
            let id = format!("job-{now}-{}", jobs.counter);
            // One of the last run could have it.
            if jobs.all.iter().all(|(other, _)| *other != id) {
                return id;
            }
        }
    }

    /// Puts a job at the end. `work` runs it, on another thread, and must
    /// return soon if the job is cancelled, even before it starts.
    pub fn add(&self, job: Job, work: impl FnOnce() + Send + 'static) {
        let id = job.status().job_id.clone();
        let mut jobs = self.lock();
        jobs.keep(id.clone(), job);
        jobs.waiting.push_back((id, Box::new(work)));
        if !jobs.working {
            jobs.working = true;
            let queue = self.clone();
            std::thread::spawn(move || queue.work());
        }
    }

    /// Keeps a job that has nothing left to run.
    pub fn add_finished(&self, job: Job) {
        let id = job.status().job_id.clone();
        self.lock().keep(id, job);
    }

    /// Before adding it again.
    pub fn forget(&self, job_id: &str) {
        self.lock().all.retain(|(id, _)| id != job_id);
    }

    fn work(&self) {
        loop {
            let work = {
                let mut jobs = self.lock();
                let Some((_, work)) = jobs.waiting.pop_front() else {
                    jobs.working = false;
                    return;
                };
                work
            };
            // One job that breaks must not take the rest of the queue with it.
            let _ = catch_unwind(AssertUnwindSafe(work));
        }
    }

    pub fn job(&self, job_id: &str) -> Option<Job> {
        let jobs = self.lock();
        let found = jobs.all.iter().find(|(id, _)| id == job_id);
        found.map(|(_, job)| job.clone())
    }

    /// In the order they were added.
    pub fn list(&self) -> Vec<BatchJobStatus> {
        let jobs: Vec<Job> = self.lock().all.iter().map(|(_, job)| job.clone()).collect();
        jobs.iter().map(Job::snapshot).collect()
    }

    /// Whether a job of that workspace is waiting, running or not recorded.
    pub fn is_busy(&self, workspace: &WorkspaceId) -> bool {
        let jobs = self.list();
        // A discarded one only waits for its disk to be recorded.
        let is_discarded = |job: &BatchJobStatus| job.waiting_for.is_some() && !job.running;
        let mut unfinished = jobs
            .iter()
            .filter(|job| !job.finalized && !is_discarded(job));
        unfinished.any(|job| job.workspace_id.as_ref() == Some(workspace))
    }

    /// The others go on as if nothing had happened.
    pub fn cancel(&self, job_id: &str) -> Result<(), String> {
        let job = self.job(job_id).ok_or_else(|| unknown(job_id))?;
        job.cancel.store(true, Ordering::Relaxed);
        let mut jobs = self.lock();
        let waiting = jobs.waiting.iter().position(|(id, _)| id == job_id);
        if let Some((_, work)) = waiting.and_then(|index| jobs.waiting.remove(index)) {
            // It is cancelled already, so this only says so. Waiting for its
            // turn would keep its files busy for nothing.
            std::thread::spawn(work);
        }
        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, Jobs> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Jobs {
    /// Never forgets a job whose result still has to be recorded.
    fn keep(&mut self, id: String, job: Job) {
        self.all.push((id, job));
        let settled = |(_, job): &(String, Job)| job.status().finalized;
        let mut extra = self
            .all
            .iter()
            .filter(|job| settled(job))
            .count()
            .saturating_sub(MAX_SETTLED_JOBS);
        self.all.retain(|job| {
            let forget = extra > 0 && settled(job);
            extra -= usize::from(forget);
            !forget
        });
    }
}

pub fn unknown(job_id: &str) -> String {
    format!("Unknown batch job: {job_id}")
}

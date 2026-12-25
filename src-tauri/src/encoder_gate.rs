//! Who gets the video encoder. The user's jobs go first: a preview only has
//! the GPU while nobody else wants it, and gives it back at once.

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

#[derive(Default)]
struct Usage {
    jobs: usize,
    gpu_jobs: usize,
    lent: bool,
}

#[derive(Default)]
pub struct EncoderGate {
    usage: Mutex<Usage>,
    returned: Condvar,
}

/// The one of this process.
pub static ENCODERS: EncoderGate = EncoderGate::new();

/// A job of the user is encoding until this is dropped.
#[must_use]
pub struct JobTurn<'a> {
    gate: &'a EncoderGate,
    on_gpu: bool,
}

/// A preview is on the GPU until this is dropped.
#[must_use]
pub struct GpuLoan<'a>(&'a EncoderGate);

impl EncoderGate {
    pub const fn new() -> Self {
        Self {
            usage: Mutex::new(Usage {
                jobs: 0,
                gpu_jobs: 0,
                lent: false,
            }),
            returned: Condvar::new(),
        }
    }

    /// For the user's jobs. Waits the instant a preview takes to leave the GPU.
    pub fn job(&self, on_gpu: bool) -> JobTurn<'_> {
        let mut usage = self.usage();
        usage.jobs += 1;
        if on_gpu {
            usage.gpu_jobs += 1;
            while usage.lent {
                usage = self
                    .returned
                    .wait(usage)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        }
        JobTurn { gate: self, on_gpu }
    }

    /// For previews. `None` while a job or another preview has it.
    pub fn borrow_gpu(&self) -> Option<GpuLoan<'_>> {
        let mut usage = self.usage();
        if usage.gpu_jobs > 0 || usage.lent {
            return None;
        }
        usage.lent = true;
        Some(GpuLoan(self))
    }

    pub fn has_jobs(&self) -> bool {
        self.usage().jobs > 0
    }

    fn usage(&self) -> MutexGuard<'_, Usage> {
        self.usage.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for JobTurn<'_> {
    fn drop(&mut self) {
        let mut usage = self.gate.usage();
        usage.jobs -= 1;
        usage.gpu_jobs -= usize::from(self.on_gpu);
    }
}

impl Drop for GpuLoan<'_> {
    fn drop(&mut self) {
        self.0.usage().lent = false;
        self.0.returned.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Duration;

    #[test]
    fn a_job_takes_the_gpu_back_from_a_preview() {
        let gate = Arc::new(EncoderGate::new());
        let loan = gate.borrow_gpu().unwrap();
        assert!(gate.borrow_gpu().is_none(), "one preview at a time");

        let jobs = Arc::clone(&gate);
        let (started, has_started) = std::sync::mpsc::channel();
        let job = std::thread::spawn(move || {
            let _turn = jobs.job(true);
            started.send(()).unwrap();
            std::thread::sleep(Duration::from_millis(50));
        });
        while !gate.has_jobs() {
            std::thread::yield_now();
        }
        assert!(has_started.try_recv().is_err(), "both were on the GPU");
        drop(loan);
        has_started.recv().unwrap();
        assert!(gate.borrow_gpu().is_none());
        job.join().unwrap();
        assert!(gate.borrow_gpu().is_some() && !gate.has_jobs());
    }

    #[test]
    fn a_job_on_the_cpu_leaves_the_gpu_free() {
        let gate = EncoderGate::new();
        let _loan = gate.borrow_gpu().unwrap();
        let _job = gate.job(false);
        assert!(gate.has_jobs());
    }
}

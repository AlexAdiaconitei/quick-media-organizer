//! Encoders that end when they are told to, and never outlive the app.
//!
//! If the app is killed, ffmpeg would go on for hours, writing to a file that
//! the next start wants to delete. And what was started may not be ffmpeg
//! itself: Chocolatey and Scoop put a small program in its place that starts
//! the real one, which would go on after killing the small one.

use std::process::Child;

/// A program and whatever it starts. All of it ends when this is dropped or
/// the app is gone, however it ends. Only Windows offers this; elsewhere just
/// the program itself can be ended, with [`Family::kill`].
#[must_use]
pub struct Family {
    #[cfg(windows)]
    group: Option<std::os::windows::io::OwnedHandle>,
}

impl Family {
    /// To be called as soon as `child` starts.
    #[cfg(windows)]
    pub fn of(child: &Child) -> Self {
        let group = windows::group_with(child);
        if group.is_none() {
            eprintln!(
                "[QMO] Could not tie a process to the app: {}",
                std::io::Error::last_os_error()
            );
        }
        Self { group }
    }

    #[cfg(not(windows))]
    pub fn of(_: &Child) -> Self {
        Self {}
    }

    /// Returns once `child`, which this was made for, and what it started are
    /// gone.
    pub fn kill(&self, child: &mut Child) {
        #[cfg(windows)]
        if let Some(group) = &self.group {
            windows::end(group);
        }
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[cfg(windows)]
mod windows {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::process::Child;
    use std::ptr::{from_mut, from_ref, null, null_mut};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicAccountingInformation,
        JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
        TerminateJobObject, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    /// How long a process that was ended may take to let go of its files.
    const PATIENCE: Duration = Duration::from_secs(2);

    /// Windows closes its only handle when the app is gone, and that ends every
    /// process in it.
    pub fn group_with(child: &Child) -> Option<OwnedHandle> {
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: a handle that is not null is ours alone. `limits` is what this
        // kind of information expects, and `child` keeps its handle open.
        unsafe {
            let group = CreateJobObjectW(null(), null());
            if group.is_null() {
                return None;
            }
            let group = OwnedHandle::from_raw_handle(group as _);
            let is_ready = SetInformationJobObject(
                group.as_raw_handle() as _,
                JobObjectExtendedLimitInformation,
                from_ref(&limits).cast(),
                size_of_val(&limits) as u32,
            ) != 0
                && AssignProcessToJobObject(group.as_raw_handle() as _, child.as_raw_handle() as _)
                    != 0;
            is_ready.then_some(group)
        }
    }

    pub fn end(group: &OwnedHandle) {
        // SAFETY: `group` is open.
        unsafe { TerminateJobObject(group.as_raw_handle() as _, 1) };
        let deadline = Instant::now() + PATIENCE;
        while has_processes(group) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn has_processes(group: &OwnedHandle) -> bool {
        let mut usage = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        // SAFETY: `usage` is what this kind of information expects, and `group`
        // is open.
        let is_known = unsafe {
            QueryInformationJobObject(
                group.as_raw_handle() as _,
                JobObjectBasicAccountingInformation,
                from_mut(&mut usage).cast(),
                size_of_val(&usage) as u32,
                null_mut(),
            )
        } != 0;
        is_known && usage.ActiveProcesses > 0
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::sync::mpsc::channel;
    use std::time::Duration;

    /// `cmd` stands for the small program and `ping` for the real one, which
    /// takes a minute.
    #[test]
    fn what_a_program_started_ends_with_it() {
        for is_killed in [true, false] {
            let mut child = Command::new("cmd")
                .args(["/c", "ping -n 60 127.0.0.1"])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let family = Family::of(&child);
            let mut output = child.stdout.take().unwrap();
            let (sender, ended) = channel();
            std::thread::spawn(move || {
                let mut byte = [0];
                output.read_exact(&mut byte).unwrap();
                sender.send(()).unwrap();
                // Open for as long as `ping` is there.
                let _ = output.read_to_end(&mut Vec::new());
                let _ = sender.send(());
            });
            let long = Duration::from_secs(20);
            ended.recv_timeout(long).expect("ping never started");
            if is_killed {
                family.kill(&mut child);
            } else {
                drop(family);
            }
            ended.recv_timeout(long).expect("ping goes on");
            let _ = child.wait();
        }
    }
}

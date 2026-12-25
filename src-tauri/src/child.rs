//! Encoders that do not outlive the app.
//!
//! If the app is killed, ffmpeg would go on for hours, writing to a file that
//! the next start wants to delete.

use std::process::Child;

/// From now on `child` ends when this process does, however it ends. Only
/// Windows offers this; elsewhere it does nothing.
#[cfg(windows)]
pub fn end_with_app(child: &Child) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;

    let Some(group) = group() else {
        return;
    };
    // SAFETY: the group is never closed, and `child` keeps its handle open.
    if unsafe { AssignProcessToJobObject(group as _, child.as_raw_handle() as _) } == 0 {
        eprintln!(
            "[QMO] Could not tie a process to the app: {}",
            std::io::Error::last_os_error()
        );
    }
}

#[cfg(not(windows))]
pub fn end_with_app(_: &Child) {}

/// Windows closes its only handle when the app is gone, and that ends every
/// process in it. The address is kept because pointers cannot be shared.
#[cfg(windows)]
fn group() -> Option<usize> {
    use std::ptr::null;
    use std::sync::OnceLock;
    use windows_sys::Win32::System::JobObjects::{
        CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    static GROUP: OnceLock<Option<usize>> = OnceLock::new();
    *GROUP.get_or_init(|| {
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: `limits` is what this kind of information expects, and lives
        // until the call returns.
        let group = unsafe {
            let group = CreateJobObjectW(null(), null());
            let is_set = !group.is_null()
                && SetInformationJobObject(
                    group,
                    JobObjectExtendedLimitInformation,
                    std::ptr::from_ref(&limits).cast(),
                    size_of_val(&limits) as u32,
                ) != 0;
            is_set.then_some(group as usize)
        };
        if group.is_none() {
            eprintln!(
                "[QMO] Encoders may outlive the app: {}",
                std::io::Error::last_os_error()
            );
        }
        group
    })
}

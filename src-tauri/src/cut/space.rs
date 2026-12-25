//! Room on the disk that receives a cut.

use std::path::Path;

/// Left free so that a cut never fills the disk to the last byte.
const MARGIN_BYTES: u64 = 64 * 1024 * 1024;

/// Bytes a cut needs while it works. Joining writes everything twice: first
/// the segments and then the result. Clips can repeat parts of the video, so
/// `kept_seconds` may be more than it lasts.
pub fn required(source_bytes: u64, kept_seconds: f64, total_seconds: f64, joins: bool) -> u64 {
    let share = (kept_seconds / total_seconds.max(0.001)).max(0.0);
    let result = (source_bytes as f64 * share * 1.02) as u64;
    result * if joins { 2 } else { 1 } + MARGIN_BYTES
}

/// Bytes the user can still write in the volume of `dir`; `None` if the system
/// does not say, which is not a reason to refuse.
#[cfg(windows)]
pub fn available(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let path: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0u64;
    // SAFETY: `path` ends in zero and outlives the call, `free` is a valid
    // place for the only answer requested, and the other two may be null.
    let succeeded = unsafe {
        GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (succeeded != 0).then_some(free)
}

#[cfg(unix)]
pub fn available(dir: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;

    let path = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
    let mut stats = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: `path` ends in zero and `stats` has room for the answer, which is
    // only read when the call reports that it was filled in.
    let stats = unsafe {
        if libc::statvfs(path.as_ptr(), stats.as_mut_ptr()) != 0 {
            return None;
        }
        stats.assume_init()
    };
    // The width of these fields changes between systems.
    #[allow(clippy::unnecessary_cast)]
    Some(stats.f_bavail as u64 * stats.f_frsize as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joining_needs_room_for_the_segments_and_the_result() {
        let one = required(1_000_000_000, 30.0, 60.0, false) - MARGIN_BYTES;
        let two = required(1_000_000_000, 30.0, 60.0, true) - MARGIN_BYTES;
        assert_eq!(one, 510_000_000);
        assert_eq!(two, 1_020_000_000);
        // Clips that overlap can last longer than the video.
        let more = required(1_000_000_000, 90.0, 60.0, false) - MARGIN_BYTES;
        assert_eq!(more, 1_530_000_000);
    }

    #[test]
    fn the_system_reports_free_space() {
        assert!(available(&std::env::temp_dir()).is_some_and(|free| free > 0));
        assert_eq!(available(Path::new("/no/such/folder/anywhere")), None);
    }
}

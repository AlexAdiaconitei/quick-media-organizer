use crate::path_util::{prefixed_name, BATCH_TEMP_PREFIX};
use filetime::FileTime;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy)]
pub struct TimestampSnapshot {
    pub accessed: FileTime,
    pub modified: FileTime,
}

pub fn read_timestamps(path: &Path) -> io::Result<TimestampSnapshot> {
    let meta = fs::metadata(path)?;
    Ok(TimestampSnapshot {
        accessed: FileTime::from_last_access_time(&meta),
        modified: FileTime::from_last_modification_time(&meta),
    })
}

pub fn apply_timestamps(path: &Path, snap: &TimestampSnapshot) -> io::Result<()> {
    filetime::set_file_times(path, snap.accessed, snap.modified)
}

pub fn copy_file_preserve(from: &Path, to: &Path) -> io::Result<u64> {
    copy_file(from, to, None)
}

/// Hears how much of a file is copied, from 0 to 1. `false` stops it.
pub type CopyWatcher<'a> = &'a dyn Fn(f64) -> bool;

fn copy_file(from: &Path, to: &Path, watch: Option<CopyWatcher>) -> io::Result<u64> {
    let snap = read_timestamps(from)?;
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    #[cfg(test)]
    faults::check_copy(to)?;
    let copied = match watch {
        Some(watch) => copy_watched(from, to, watch)?,
        None => fs::copy(from, to)?,
    };
    let dated = with_write_access(to, |path| apply_timestamps(path, &snap));
    if let Err(error) = dated {
        let _ = remove_file(to);
        return Err(error);
    }
    #[cfg(test)]
    steps::taken(to);
    Ok(copied)
}

/// The error of a copy that its watcher stopped.
pub fn is_cancelled(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::Interrupted
}

/// What `fs::copy` does, which is all that there is in the file.
#[cfg(windows)]
fn copy_watched(from: &Path, to: &Path, watch: CopyWatcher) -> io::Result<u64> {
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::Storage::FileSystem::{
        CopyFileExW, PROGRESS_CANCEL, PROGRESS_CONTINUE,
    };

    struct Copy<'a> {
        watch: CopyWatcher<'a>,
        is_cancelled: bool,
    }

    unsafe extern "system" fn progress(
        total: i64,
        done: i64,
        _: i64,
        _: i64,
        _: u32,
        _: u32,
        _: HANDLE,
        _: HANDLE,
        data: *const c_void,
    ) -> u32 {
        // SAFETY: it is the `Copy` below, which outlives the call and which
        // nobody else uses meanwhile.
        let copy = unsafe { &mut *data.cast_mut().cast::<Copy>() };
        let part = if total > 0 {
            done as f64 / total as f64
        } else {
            1.0
        };
        copy.is_cancelled = !(copy.watch)(part);
        match copy.is_cancelled {
            true => PROGRESS_CANCEL,
            false => PROGRESS_CONTINUE,
        }
    }

    let size = fs::metadata(from)?.len();
    let (from, to) = (wide_path(from)?, wide_path(to)?);
    let mut copy = Copy {
        watch,
        is_cancelled: false,
    };
    // SAFETY: the paths are NUL-terminated strings and `copy` is what
    // `progress` expects. All of them outlive the call.
    let copied = unsafe {
        CopyFileExW(
            from.as_ptr(),
            to.as_ptr(),
            Some(progress),
            (&raw mut copy).cast(),
            std::ptr::null_mut(),
            0,
        )
    };
    match copied {
        // Windows has already deleted what there was of it.
        0 if copy.is_cancelled => Err(io::ErrorKind::Interrupted.into()),
        0 => Err(io::Error::last_os_error()),
        _ => Ok(size),
    }
}

/// The system copies what a loop of ours would leave out, such as the tags of
/// macOS, but it cannot be stopped: that waits for the end of the file.
#[cfg(not(windows))]
fn copy_watched(from: &Path, to: &Path, watch: CopyWatcher) -> io::Result<u64> {
    let size = fs::metadata(from)?.len().max(1);
    std::thread::scope(|scope| {
        let copying = scope.spawn(|| fs::copy(from, to));
        let mut goes_on = true;
        while !copying.is_finished() {
            let done = fs::metadata(to).map_or(0, |copy| copy.len());
            goes_on &= watch((done as f64 / size as f64).min(1.0));
            std::thread::sleep(Duration::from_millis(50));
        }
        let copied = copying
            .join()
            .map_err(|_| io::Error::other("The copy stopped unexpectedly."))??;
        match goes_on {
            true => Ok(copied),
            false => Err(io::ErrorKind::Interrupted.into()),
        }
    })
}

/// Read-only files too, which Windows refuses to delete.
pub fn remove_file(path: &Path) -> io::Result<()> {
    let removed = match fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            with_write_access(path, |path| fs::remove_file(path))
        }
        result => result,
    };
    #[cfg(test)]
    steps::taken(path);
    removed
}

/// Windows does not let anyone date or delete a read-only file. Elsewhere that
/// depends on its folder and its owner.
#[cfg(windows)]
#[expect(
    clippy::permissions_set_readonly_false,
    reason = "it only opens a file to everyone on Unix"
)]
fn with_write_access(path: &Path, act: impl Fn(&Path) -> io::Result<()>) -> io::Result<()> {
    let original = fs::metadata(path)?.permissions();
    if !original.readonly() {
        return act(path);
    }
    let mut writable = original.clone();
    writable.set_readonly(false);
    fs::set_permissions(path, writable)?;
    let result = act(path);
    if path.exists() {
        fs::set_permissions(path, original)?;
    }
    result
}

#[cfg(not(windows))]
fn with_write_access(path: &Path, act: impl Fn(&Path) -> io::Result<()>) -> io::Result<()> {
    act(path)
}

/// Moves a file with its timestamps. Never replaces another one: if `to` is
/// taken the error is `AlreadyExists` and nothing changes.
pub fn move_file_preserve(from: &Path, to: &Path) -> io::Result<()> {
    move_file(from, to, None)
}

fn move_file(from: &Path, to: &Path, watch: Option<CopyWatcher>) -> io::Result<()> {
    // Also while it is copied to another disk and deleted from this one.
    let _hold = crate::readers::hold(from);
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    match rename_new(from, to) {
        Err(err) if is_cross_device(&err) => move_to_another_disk(from, to, watch),
        result => result,
    }
}

/// The copy arrives under a temporary name the queue ignores, so only a whole
/// file ever gets the final one.
fn move_to_another_disk(from: &Path, to: &Path, watch: Option<CopyWatcher>) -> io::Result<()> {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let prefix = format!(
        "{BATCH_TEMP_PREFIX}move-{}-{}-",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    );
    let arriving = to.with_file_name(prefixed_name(&prefix, to));
    if let Err(error) = copy_file(from, &arriving, watch).and_then(|_| rename_new(&arriving, to)) {
        let _ = remove_file(&arriving);
        return Err(error);
    }
    remove_file(from).inspect_err(|_| {
        let _ = remove_file(to);
    })
}

/// A rename within a volume. `fs::rename` replaces the destination on every
/// system. This one fails with `AlreadyExists`, and the system checks and moves
/// in a single step.
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    // Windows does not rename what ffmpeg is reading for a preview.
    let _hold = crate::readers::hold(from);
    #[cfg(test)]
    faults::check_rename(from, to)?;
    let renamed = rename_if_free(from, to);
    #[cfg(test)]
    steps::taken(to);
    renamed
}

/// With the computer busy, a scan of milliseconds can take a good part of a
/// second.
const HELD_AT_MOST: Duration = Duration::from_secs(2);

/// Tries again while `is_held` says that someone has the file, but not forever.
/// On Windows, antivirus and backup tools hold files for a moment.
pub fn while_held<T>(
    is_held: impl Fn(&io::Error) -> bool,
    mut act: impl FnMut() -> io::Result<T>,
) -> io::Result<T> {
    let give_up = Instant::now() + HELD_AT_MOST;
    loop {
        match act() {
            Err(error) if is_held(&error) && Instant::now() < give_up => {
                std::thread::sleep(Duration::from_millis(25));
            }
            result => return result,
        }
    }
}

/// Someone has the file open in a way that keeps it where it is.
pub fn is_open_elsewhere(error: &io::Error) -> bool {
    const ERROR_SHARING_VIOLATION: i32 = 32;
    cfg!(windows) && error.raw_os_error() == Some(ERROR_SHARING_VIOLATION)
}

/// [`rename_new`] for jobs, whose work would be lost. The app itself reads the
/// videos of an album when it opens, and ffprobe keeps them where they are.
pub fn rename_once_free(from: &Path, to: &Path) -> io::Result<()> {
    while_held(is_open_elsewhere, || rename_new(from, to))
}

/// [`move_file_preserve`] for files that the app itself may still be reading.
pub fn move_once_free(from: &Path, to: &Path) -> io::Result<()> {
    while_held(is_open_elsewhere, || move_file_preserve(from, to))
}

/// The same, saying how much of the file is copied if it goes to another disk.
pub fn move_watched(from: &Path, to: &Path, watch: CopyWatcher) -> io::Result<()> {
    while_held(is_open_elsewhere, || move_file(from, to, Some(watch)))
}

#[cfg(windows)]
fn rename_if_free(from: &Path, to: &Path) -> io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;

    let (from, to) = (wide_path(from)?, wide_path(to)?);
    // SAFETY: both are NUL-terminated strings that outlive the call.
    match unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } {
        0 => Err(io::Error::last_os_error()),
        _ => Ok(()),
    }
}

#[cfg(not(windows))]
fn rename_if_free(from: &Path, to: &Path) -> io::Result<()> {
    rename_by_linking(from, to)
}

/// A path as the Windows API takes it. Near the old limit of 260 characters
/// it needs the `\\?\` form, which `std` also adds on its own.
#[cfg(windows)]
fn wide_path(path: &Path) -> io::Result<Vec<u16>> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Component, Prefix};

    const LONG: usize = 240;
    let path = std::path::absolute(path)?;
    let mut full = OsString::new();
    if path.as_os_str().len() < LONG {
        full.push(&path);
    } else {
        let mut parts = path.components();
        match parts.next() {
            Some(Component::Prefix(prefix)) => match prefix.kind() {
                Prefix::UNC(server, share) => {
                    full.push(r"\\?\UNC\");
                    full.push(server);
                    full.push(r"\");
                    full.push(share);
                    full.push(parts.as_path());
                }
                Prefix::Disk(_) => {
                    full.push(r"\\?\");
                    full.push(&path);
                }
                _ => full.push(&path),
            },
            _ => full.push(&path),
        }
    }
    let mut wide: Vec<u16> = full.encode_wide().collect();
    if wide.contains(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    wide.push(0);
    Ok(wide)
}

/// Unlike a rename, a hard link refuses a name that is taken.
#[cfg(any(not(windows), test))]
fn rename_by_linking(from: &Path, to: &Path) -> io::Result<()> {
    match fs::hard_link(from, to) {
        Ok(()) => fs::remove_file(from).inspect_err(|_| {
            let _ = fs::remove_file(to);
        }),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::AlreadyExists | io::ErrorKind::NotFound
            ) || is_cross_device(&error) =>
        {
            Err(error)
        }
        // exFAT and some network shares have no hard links: keep the name with
        // an empty file for the instant until the rename.
        Err(_) => {
            fs::File::create_new(to)?;
            fs::rename(from, to).inspect_err(|_| {
                let _ = fs::remove_file(to);
            })
        }
    }
}

pub fn rollback_moves(moves: &[(PathBuf, PathBuf)]) {
    for (from, to) in moves.iter().rev() {
        if from.exists() && !to.exists() {
            let _ = move_file_preserve(from, to);
        }
    }
}

pub fn execute_moves(
    sources: &[PathBuf],
    dest_names: &[String],
    dest_dir: &Path,
) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    if sources.len() != dest_names.len() {
        return Err("Internal error: source/destination count mismatch.".into());
    }

    let mut completed: Vec<(PathBuf, PathBuf)> = Vec::new();
    for (source, name) in sources.iter().zip(dest_names.iter()) {
        let dest = dest_dir.join(name);
        if let Err(err) = move_file_preserve(source, &dest) {
            rollback_moves(
                &completed
                    .iter()
                    .map(|(from, to)| (from.clone(), to.clone()))
                    .collect::<Vec<_>>(),
            );
            return Err(format!("Failed to move {}: {err}", source.display()));
        }
        completed.push((dest, source.clone()));
    }
    Ok(completed)
}

/// A rename that crossed a volume boundary, so the caller can fall back to
/// copy + delete.
///
/// The codes are per-platform and do not overlap: Windows reports
/// `ERROR_NOT_SAME_DEVICE` (17) from `MoveFileExW`, while Unix reports `EXDEV`
/// (18 on Linux/macOS, 152 on Solaris-likes). Matching them all everywhere
/// would be wrong -- 18 on Windows is `ERROR_NO_MORE_FILES`.
fn is_cross_device(err: &io::Error) -> bool {
    #[cfg(windows)]
    {
        matches!(err.raw_os_error(), Some(17))
    }
    #[cfg(not(windows))]
    {
        matches!(err.raw_os_error(), Some(18) | Some(152))
    }
}

/// Disks that fail, for tests.
#[cfg(test)]
pub mod faults {
    use std::io;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    #[derive(Clone, Copy)]
    pub enum Fault {
        /// The folder is on a disk of its own.
        OtherDisk,
        /// Nothing can be copied to it.
        Full,
        /// Nothing can be moved in or out.
        Refuses(io::ErrorKind),
    }

    static ACTIVE: Mutex<Vec<(PathBuf, Fault)>> = Mutex::new(Vec::new());

    /// Lasts until it is dropped.
    pub struct Guard(PathBuf);

    pub fn inject(folder: &Path, fault: Fault) -> Guard {
        ACTIVE.lock().unwrap().push((folder.to_path_buf(), fault));
        Guard(folder.to_path_buf())
    }

    impl Drop for Guard {
        fn drop(&mut self) {
            ACTIVE.lock().unwrap().retain(|(path, _)| *path != self.0);
        }
    }

    pub(super) fn check_rename(from: &Path, to: &Path) -> io::Result<()> {
        for (folder, fault) in ACTIVE.lock().unwrap().iter() {
            let (leaves, enters) = (from.starts_with(folder), to.starts_with(folder));
            match fault {
                Fault::OtherDisk if leaves != enters => {
                    let code = if cfg!(windows) { 17 } else { 18 };
                    return Err(io::Error::from_raw_os_error(code));
                }
                Fault::Refuses(kind) if leaves || enters => return Err((*kind).into()),
                _ => {}
            }
        }
        Ok(())
    }

    pub(super) fn check_copy(to: &Path) -> io::Result<()> {
        let active = ACTIVE.lock().unwrap();
        let is_full = |(folder, fault): &(PathBuf, Fault)| {
            to.starts_with(folder) && matches!(fault, Fault::Full)
        };
        match active.iter().any(is_full) {
            true => Err(io::ErrorKind::StorageFull.into()),
            false => Ok(()),
        }
    }
}

/// Lets a test look at the disk after each change, which is where the app can
/// be killed.
#[cfg(test)]
pub mod steps {
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};

    type Look = Arc<dyn Fn() + Send + Sync>;
    static WATCHED: Mutex<Vec<(PathBuf, Look)>> = Mutex::new(Vec::new());

    /// Lasts until it is dropped.
    pub struct Watch(PathBuf);

    pub fn watch(folder: &Path, look: impl Fn() + Send + Sync + 'static) -> Watch {
        let entry = (folder.to_path_buf(), Arc::new(look) as Look);
        WATCHED.lock().unwrap().push(entry);
        Watch(folder.to_path_buf())
    }

    impl Drop for Watch {
        fn drop(&mut self) {
            WATCHED.lock().unwrap().retain(|(path, _)| *path != self.0);
        }
    }

    pub fn taken(changed: &Path) {
        let watched = WATCHED.lock().unwrap();
        let mut found = watched.iter().filter(|(path, _)| changed.starts_with(path));
        let look = found.next().map(|(_, look)| Arc::clone(look));
        drop(watched);
        if let Some(look) = look {
            look();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_move_never_replaces_a_file() {
        type Move = fn(&Path, &Path) -> io::Result<()>;
        let ways: [Move; 3] = [move_file_preserve, rename_by_linking, |from, to| {
            move_to_another_disk(from, to, None)
        }];
        for way in ways {
            let dir = tempfile::tempdir().unwrap();
            let (from, to) = (dir.path().join("from.jpg"), dir.path().join("to.jpg"));
            fs::write(&from, "mine").unwrap();
            fs::write(&to, "theirs").unwrap();
            let error = way(&from, &to).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
            assert_eq!(fs::read_to_string(&from).unwrap(), "mine");
            assert_eq!(fs::read_to_string(&to).unwrap(), "theirs");

            fs::remove_file(&to).unwrap();
            let before = read_timestamps(&from).unwrap().modified;
            let mut permissions = fs::metadata(&from).unwrap().permissions();
            permissions.set_readonly(true);
            fs::set_permissions(&from, permissions).unwrap();
            way(&from, &to).unwrap();
            assert_eq!(fs::read_to_string(&to).unwrap(), "mine");
            assert_eq!(read_timestamps(&to).unwrap().modified, before);
            assert!(fs::metadata(&to).unwrap().permissions().readonly());
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        }
    }

    #[test]
    fn files_deep_inside_long_paths_are_moved() {
        let dir = tempfile::tempdir().unwrap();
        let deep = dir.path().join("a".repeat(120)).join("b".repeat(120));
        fs::create_dir_all(&deep).unwrap();
        fs::write(deep.join("a.jpg"), "photo").unwrap();
        move_file_preserve(&deep.join("a.jpg"), &deep.join("_deleted/a.jpg")).unwrap();
        assert_eq!(fs::read(deep.join("_deleted/a.jpg")).unwrap(), b"photo");

        // The administrative share is not available everywhere.
        let text = deep.to_string_lossy().replacen(':', "$", 1);
        let share = Path::new(r"\\localhost").join(text);
        if cfg!(windows) && share.is_dir() {
            move_file_preserve(&share.join("_deleted/a.jpg"), &share.join("b.jpg")).unwrap();
            assert!(deep.join("b.jpg").is_file());
        }
    }
}

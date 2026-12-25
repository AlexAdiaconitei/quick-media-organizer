//! What previews leave on disk. All of it can be made again, so it is dropped
//! when it takes too much room, except what is on screen or was just made.

use crate::cut::available_space;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

/// Goes up when previews made by older versions are no longer valid.
const VERSION: u32 = 1;
/// Something may still be about to show what was made this recently.
const RECENT: Duration = Duration::from_secs(600);
/// Previews never fill the disk beyond this.
const KEEP_FREE_BYTES: u64 = 1_000_000_000;

pub struct DiskCache {
    dir: PathBuf,
    max_bytes: AtomicU64,
    in_use: Mutex<HashMap<String, usize>>,
}

/// Nothing under this key is deleted until every lease is dropped.
#[must_use]
pub struct Lease {
    cache: Arc<DiskCache>,
    key: String,
}

impl Drop for Lease {
    fn drop(&mut self) {
        let mut in_use = self.cache.in_use();
        if let Some(leases) = in_use.get_mut(&self.key) {
            *leases -= 1;
            if *leases == 0 {
                in_use.remove(&self.key);
            }
        }
    }
}

/// One preview: a file, or a folder with its pieces.
struct Entry {
    path: PathBuf,
    key: String,
    bytes: u64,
    used: SystemTime,
}

impl DiskCache {
    pub fn new(dir: PathBuf, max_bytes: u64) -> Arc<Self> {
        Arc::new(Self {
            dir,
            max_bytes: AtomicU64::new(max_bytes),
            in_use: Mutex::default(),
        })
    }

    /// Where `key` keeps the file or folder that ends in `suffix`.
    pub fn path(&self, key: &str, suffix: &str) -> PathBuf {
        self.dir.join(format!("{key}{suffix}"))
    }

    pub fn lease(self: &Arc<Self>, key: &str) -> Lease {
        *self.in_use().entry(key.to_string()).or_default() += 1;
        Lease {
            cache: Arc::clone(self),
            key: key.to_string(),
        }
    }

    pub fn set_limit(&self, max_bytes: u64) {
        self.max_bytes.store(max_bytes, Ordering::Relaxed);
        self.prune(0);
    }

    pub fn limit(&self) -> u64 {
        self.max_bytes.load(Ordering::Relaxed)
    }

    /// Frees what is needed to add `bytes`. False when the disk has no room
    /// for them even so. Going over the limit is fine: it only decides how
    /// much of the rest is kept.
    pub fn make_room(&self, bytes: u64) -> bool {
        if fs::create_dir_all(&self.dir).is_err() {
            return false;
        }
        self.prune(bytes);
        if self.disk_has_room(bytes) {
            return true;
        }
        self.prune(u64::MAX);
        self.disk_has_room(bytes)
    }

    pub fn disk_has_room(&self, bytes: u64) -> bool {
        available_space(&self.dir).is_none_or(|free| free >= bytes.saturating_add(KEEP_FREE_BYTES))
    }

    /// Drops what has gone unused the longest until everything else and
    /// `coming` fit in the limit.
    pub fn prune(&self, coming: u64) {
        let mut entries = self.entries();
        let mut total: u64 = entries.iter().map(|entry| entry.bytes).sum();
        let allowed = self.limit().saturating_sub(coming);
        entries.sort_by_key(|entry| entry.used);
        for entry in entries {
            let interrupted = entry.path.to_string_lossy().ends_with(".part.mp4");
            if total <= allowed && !interrupted {
                continue;
            }
            // Held while deleting, so that nobody starts using it halfway.
            let in_use = self.in_use();
            let recent = entry.used.elapsed().map_or(true, |age| age < RECENT);
            if recent || in_use.contains_key(&entry.key) {
                continue;
            }
            let deleted = if entry.path.is_dir() {
                fs::remove_dir_all(&entry.path)
            } else {
                fs::remove_file(&entry.path)
            };
            if deleted.is_ok() {
                total = total.saturating_sub(entry.bytes);
            }
        }
    }

    /// Everything in the folder goes, except what someone has a lease on.
    pub fn clear(&self) {
        let found = fs::read_dir(&self.dir).into_iter().flatten();
        for entry in found.filter_map(Result::ok) {
            let name = entry.file_name();
            // Held while deleting, so that nobody starts using it halfway.
            let in_use = self.in_use();
            if name
                .to_str()
                .and_then(key_of)
                .is_none_or(|key| !in_use.contains_key(key))
            {
                delete_tree(&entry.path());
            }
        }
    }

    /// Only what this cache wrote: others keep their own things next to it.
    fn entries(&self) -> Vec<Entry> {
        let Ok(found) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        found
            .filter_map(Result::ok)
            .filter_map(|found| {
                let key = key_of(found.file_name().to_str()?)?.to_string();
                let meta = found.metadata().ok()?;
                let mut entry = Entry {
                    path: found.path(),
                    key,
                    bytes: 0,
                    used: SystemTime::UNIX_EPOCH,
                };
                entry.add(&meta);
                if meta.is_dir() {
                    let pieces = fs::read_dir(&entry.path).ok()?;
                    for piece in pieces.filter_map(Result::ok) {
                        entry.add(&piece.metadata().ok()?);
                    }
                }
                Some(entry)
            })
            .collect()
    }

    fn in_use(&self) -> std::sync::MutexGuard<'_, HashMap<String, usize>> {
        self.in_use.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Entry {
    fn add(&mut self, meta: &fs::Metadata) {
        if meta.is_file() {
            self.bytes += meta.len();
        }
        self.used = self.used.max(meta.modified().unwrap_or(SystemTime::now()));
    }
}

/// So that it is dropped later than what nobody looks at.
pub fn mark_used(path: &Path) {
    let _ = filetime::set_file_mtime(path, filetime::FileTime::now());
}

/// The same for a file that was renamed or moved, which is what this app is
/// for, and different once its content changes.
pub fn key_for(source: &Path) -> std::io::Result<String> {
    let mut file = fs::File::open(source)?;
    let meta = file.metadata()?;
    let mut start = Vec::new();
    file.by_ref().take(64 * 1024).read_to_end(&mut start)?;
    let mut hasher = DefaultHasher::new();
    (VERSION, meta.len(), meta.modified()?, start).hash(&mut hasher);
    Ok(format!("{:016x}", hasher.finish()))
}

/// `remove_dir_all` stops at the first file that another program has open.
pub fn delete_tree(root: &Path) {
    let entries = walkdir::WalkDir::new(root).contents_first(true);
    for entry in entries.into_iter().filter_map(Result::ok) {
        let _ = if entry.file_type().is_dir() {
            fs::remove_dir(entry.path())
        } else {
            fs::remove_file(entry.path())
        };
    }
}

fn key_of(name: &str) -> Option<&str> {
    let key = name.get(..16)?;
    let ours = key.bytes().all(|byte| byte.is_ascii_hexdigit());
    (ours && matches!(name.as_bytes().get(16), None | Some(b'.'))).then_some(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "aaaaaaaaaaaaaaaa";
    const B: &str = "bbbbbbbbbbbbbbbb";

    fn cache(dir: &Path, max_bytes: u64) -> Arc<DiskCache> {
        DiskCache::new(dir.join("previews"), max_bytes)
    }

    fn add(cache: &DiskCache, name: &str, bytes: usize, minutes_ago: u64) -> PathBuf {
        let path = cache.dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, vec![0; bytes]).unwrap();
        let used = SystemTime::now() - Duration::from_secs(minutes_ago * 60);
        filetime::set_file_mtime(&path, used.into()).unwrap();
        path
    }

    /// H16: a copy over the limit was deleted right after being made.
    #[test]
    fn a_preview_larger_than_the_limit_survives_the_cleanup() {
        let dir = tempfile::tempdir().unwrap();
        let cache = cache(dir.path(), 50);
        let old = add(&cache, &format!("{B}.mp4"), 40, 60);
        let made = add(&cache, &format!("{A}.mp4"), 100, 0);
        cache.prune(0);
        assert!(made.exists());
        assert!(!old.exists());
    }

    #[test]
    fn what_is_on_screen_is_kept_however_old_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let cache = cache(dir.path(), 50);
        let shown = add(&cache, &format!("{A}.mp4"), 100, 6000);
        let lease = cache.lease(A);
        let second = cache.lease(A);
        cache.make_room(1000);
        drop(second);
        cache.set_limit(0);
        assert!(shown.exists());
        drop(lease);
        cache.prune(0);
        assert!(!shown.exists());
    }

    #[test]
    fn the_oldest_go_first_and_only_as_many_as_needed() {
        let dir = tempfile::tempdir().unwrap();
        let cache = cache(dir.path(), 250);
        let older = add(&cache, &format!("{A}.mp4"), 100, 90);
        let old = add(&cache, &format!("{B}.mp4"), 100, 60);
        cache.make_room(100);
        assert!(!older.exists() && old.exists());
    }

    #[test]
    fn a_folder_counts_and_goes_as_a_whole() {
        let dir = tempfile::tempdir().unwrap();
        let cache = cache(dir.path(), 150);
        for piece in ["00000.m4s", "00001.m4s"] {
            add(&cache, &format!("{A}.light/{piece}"), 100, 90);
        }
        let folder = cache.path(A, ".light");
        let long_ago = SystemTime::now() - Duration::from_secs(90 * 60);
        // Windows does not date folders through a plain handle.
        if filetime::set_file_mtime(&folder, long_ago.into()).is_err() {
            return;
        }
        cache.prune(0);
        assert!(!folder.exists());
    }

    #[test]
    fn files_of_others_are_neither_counted_nor_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let cache = cache(dir.path(), 50);
        let photo = add(&cache, &format!("photos/{A}.jpg"), 500, 9000);
        let other = add(&cache, "holiday.mp4", 500, 9000);
        let mine = add(&cache, &format!("{B}.mp4"), 40, 9000);
        cache.prune(0);
        assert!(photo.exists() && other.exists() && mine.exists());
        cache.set_limit(0);
        assert!(photo.exists() && other.exists() && !mine.exists());
    }

    #[test]
    fn what_an_interrupted_copy_left_is_deleted_without_waiting_for_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let cache = cache(dir.path(), 1000);
        let half = add(&cache, &format!("{A}.part.mp4"), 10, 60);
        let writing = add(&cache, &format!("{B}.part.mp4"), 10, 0);
        cache.prune(0);
        assert!(!half.exists() && writing.exists());
    }

    #[test]
    fn a_disk_without_room_is_noticed_before_writing() {
        let dir = tempfile::tempdir().unwrap();
        let cache = cache(dir.path(), 1000);
        assert!(!cache.make_room(u64::MAX / 2));
        assert!(!cache.make_room(u64::MAX));
    }

    #[test]
    fn the_key_follows_the_content_and_not_the_name() {
        let dir = tempfile::tempdir().unwrap();
        let (first, second) = (dir.path().join("a.mp4"), dir.path().join("b.mp4"));
        fs::write(&first, "video").unwrap();
        let key = key_for(&first).unwrap();
        assert_eq!(key_of(&format!("{key}.light")), Some(key.as_str()));
        fs::rename(&first, &second).unwrap();
        assert_eq!(key_for(&second).unwrap(), key);
        fs::write(&second, "trimmed").unwrap();
        assert_ne!(key_for(&second).unwrap(), key);
    }
}

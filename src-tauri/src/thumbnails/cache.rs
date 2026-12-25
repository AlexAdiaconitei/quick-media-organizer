//! Rendered images on disk. Losing any of them only costs rendering it again.

use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

/// Goes up when the same photo has to be rendered differently.
const RENDER_VERSION: u32 = 1;
/// How many new files between two looks at the size of the folder.
const STORES_PER_PRUNE: usize = 500;
/// Something may be showing what was written this recently.
const IN_USE: Duration = Duration::from_secs(600);
/// Marking a file as used on every read would write to disk while scrolling.
const TOUCH_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

pub struct ImageCache {
    dir: PathBuf,
    max_bytes: u64,
    stores: AtomicUsize,
}

impl ImageCache {
    pub fn new(dir: PathBuf, max_bytes: u64) -> Self {
        Self {
            dir,
            max_bytes,
            stores: AtomicUsize::new(0),
        }
    }

    /// The rendered copy of `source` as it is now, from disk or from `render`.
    /// The name depends on path, size and date, so an edited file gets another.
    pub fn get_or_render<E: From<std::io::Error>>(
        &self,
        source: &Path,
        render: impl FnOnce() -> Result<Vec<u8>, E>,
    ) -> Result<PathBuf, E> {
        let file = self.dir.join(name_for(source)?);
        if let Ok(meta) = fs::metadata(&file) {
            if age(&meta).is_some_and(|age| age > TOUCH_AFTER) {
                let _ = filetime::set_file_mtime(&file, filetime::FileTime::now());
            }
            return Ok(file);
        }

        let image = render()?;
        self.store(&file, &image)?;
        // Also on the first one, for what earlier sessions left.
        if self
            .stores
            .fetch_add(1, Ordering::Relaxed)
            .is_multiple_of(STORES_PER_PRUNE)
        {
            self.prune();
        }
        Ok(file)
    }

    /// The final name means "finished": nobody sees half an image.
    fn store(&self, file: &Path, image: &[u8]) -> std::io::Result<()> {
        static TEMPORARY: AtomicUsize = AtomicUsize::new(0);
        fs::create_dir_all(&self.dir)?;
        let partial = file.with_extension(format!(
            "{}-{}.part",
            std::process::id(),
            TEMPORARY.fetch_add(1, Ordering::Relaxed)
        ));
        let stored = fs::write(&partial, image).and_then(|()| fs::rename(&partial, file));
        if stored.is_err() {
            let _ = fs::remove_file(&partial);
        }
        stored
    }

    /// Drops what has gone unused the longest until the rest fits.
    fn prune(&self) {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };
        let mut files: Vec<_> = entries
            .filter_map(Result::ok)
            .filter_map(|entry| Some((entry.path(), entry.metadata().ok()?)))
            .filter(|(_, meta)| meta.is_file())
            .collect();
        let mut total: u64 = files.iter().map(|(_, meta)| meta.len()).sum();
        files.sort_by_cached_key(|(_, meta)| meta.modified().ok());
        for (path, meta) in files {
            if total <= self.max_bytes {
                break;
            }
            let in_use = age(&meta).is_none_or(|age| age < IN_USE);
            if !in_use && fs::remove_file(&path).is_ok() {
                total -= meta.len();
            }
        }
    }
}

fn age(meta: &fs::Metadata) -> Option<Duration> {
    SystemTime::now().duration_since(meta.modified().ok()?).ok()
}

fn name_for(source: &Path) -> std::io::Result<String> {
    let meta = fs::metadata(source)?;
    let mut hasher = DefaultHasher::new();
    (RENDER_VERSION, source, meta.len(), meta.modified()?).hash(&mut hasher);
    Ok(format!("{:016x}.jpg", hasher.finish()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct Fixture {
        dir: tempfile::TempDir,
        source: PathBuf,
        renders: Cell<usize>,
    }

    impl Fixture {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let source = dir.path().join("photo.jpg");
            fs::write(&source, "original").unwrap();
            Self {
                dir,
                source,
                renders: Cell::new(0),
            }
        }

        fn cache(&self, max_bytes: u64) -> ImageCache {
            ImageCache::new(self.dir.path().join("cache"), max_bytes)
        }

        fn get(&self, cache: &ImageCache) -> PathBuf {
            cache
                .get_or_render(&self.source, || {
                    self.renders.set(self.renders.get() + 1);
                    Ok::<_, std::io::Error>(vec![0; 100])
                })
                .unwrap()
        }
    }

    #[test]
    fn an_unchanged_file_is_rendered_once_even_across_sessions() {
        let fixture = Fixture::new();
        let first = fixture.get(&fixture.cache(1000));
        assert_eq!(fixture.get(&fixture.cache(1000)), first);
        assert_eq!(fixture.renders.get(), 1);
    }

    #[test]
    fn a_file_with_another_date_or_size_is_rendered_again() {
        let fixture = Fixture::new();
        let cache = fixture.cache(1000);
        let first = fixture.get(&cache);
        filetime::set_file_mtime(
            &fixture.source,
            filetime::FileTime::from_unix_time(1_700_000_000, 0),
        )
        .unwrap();
        let second = fixture.get(&cache);
        fs::write(&fixture.source, "edited and longer").unwrap();
        filetime::set_file_mtime(
            &fixture.source,
            filetime::FileTime::from_unix_time(1_700_000_000, 0),
        )
        .unwrap();
        let third = fixture.get(&cache);
        assert_eq!(fixture.renders.get(), 3);
        assert!(first != second && second != third);
    }

    #[test]
    fn a_failed_render_leaves_nothing_behind() {
        let fixture = Fixture::new();
        let cache = fixture.cache(1000);
        let failed =
            cache.get_or_render(&fixture.source, || Err(std::io::Error::other("unreadable")));
        assert!(failed.is_err());
        assert!(!cache.dir.exists());
        fixture.get(&cache);
        assert_eq!(fixture.renders.get(), 1);
    }

    #[test]
    fn a_full_cache_drops_the_oldest_and_keeps_what_was_just_made() {
        let fixture = Fixture::new();
        let cache = fixture.cache(250);
        fs::create_dir_all(&cache.dir).unwrap();
        for (name, days) in [("old", 9), ("older", 10), ("recent", 2)] {
            let file = cache.dir.join(name);
            fs::write(&file, [0; 100]).unwrap();
            let used = SystemTime::now() - Duration::from_secs(days * 86_400);
            filetime::set_file_mtime(&file, used.into()).unwrap();
        }
        let made = fixture.get(&cache);
        assert!(made.exists() && cache.dir.join("recent").exists());
        assert!(!cache.dir.join("old").exists() && !cache.dir.join("older").exists());
    }
}

//! Which files are being worked on, and by how many.
//!
//! Jobs take minutes, and meanwhile the user keeps organizing. Whoever is
//! going to read or change a file claims it first: jobs for as long as they
//! need it, a rename for the instant it lasts. What nobody claimed is free.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Shared by everything that touches the user's files. Clones are the same
/// set of locks.
#[derive(Clone, Default)]
pub struct FileLocks(Arc<Mutex<HashMap<PathBuf, Usage>>>);

enum Usage {
    /// By this many. None of them changes it.
    Read(usize),
    Written,
}

/// Someone else is using this file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileInUse(pub PathBuf);

impl FileInUse {
    pub fn file_name(&self) -> String {
        let name = self.0.file_name().unwrap_or(self.0.as_os_str());
        name.to_string_lossy().into_owned()
    }
}

/// The files are ours until this is dropped.
#[must_use]
pub struct FileClaim {
    locks: FileLocks,
    read: Vec<PathBuf>,
    written: Vec<PathBuf>,
}

impl FileLocks {
    /// Claims all of the files or none. Those in `read` can be shared with
    /// others that only read them. Those in `written` can be renamed, replaced
    /// or created, and do not need to exist yet.
    pub fn claim<P: AsRef<Path>>(&self, read: &[P], written: &[P]) -> Result<FileClaim, FileInUse> {
        let mut identify = Identify::default();
        let written: HashMap<PathBuf, &Path> = written
            .iter()
            .map(|path| (identify.key(path.as_ref()), path.as_ref()))
            .collect();
        let read: HashMap<PathBuf, &Path> = read
            .iter()
            .map(|path| (identify.key(path.as_ref()), path.as_ref()))
            .filter(|(key, _)| !written.contains_key(key))
            .collect();

        let mut files = self.lock();
        for (key, path) in &written {
            if files.contains_key(key) {
                return Err(FileInUse(path.to_path_buf()));
            }
        }
        for (key, path) in &read {
            if matches!(files.get(key), Some(Usage::Written)) {
                return Err(FileInUse(path.to_path_buf()));
            }
        }
        for key in written.keys() {
            files.insert(key.clone(), Usage::Written);
        }
        for key in read.keys() {
            match files.get_mut(key) {
                Some(Usage::Read(readers)) => *readers += 1,
                _ => {
                    files.insert(key.clone(), Usage::Read(1));
                }
            }
        }
        drop(files);
        Ok(FileClaim {
            locks: self.clone(),
            read: read.into_keys().collect(),
            written: written.into_keys().collect(),
        })
    }

    /// The first of `paths` that someone uses, even just to read it.
    pub fn first_in_use<P: AsRef<Path>>(&self, paths: &[P]) -> Option<FileInUse> {
        let mut identify = Identify::default();
        let keys: Vec<PathBuf> = paths
            .iter()
            .map(|path| identify.key(path.as_ref()))
            .collect();
        let files = self.lock();
        keys.iter()
            .position(|key| files.contains_key(key))
            .map(|index| FileInUse(paths[index].as_ref().to_path_buf()))
    }

    pub fn is_in_use(&self, path: &Path) -> bool {
        self.first_in_use(&[path]).is_some()
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<PathBuf, Usage>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for FileClaim {
    fn drop(&mut self) {
        let mut files = self.locks.lock();
        for key in &self.written {
            files.remove(key);
        }
        for key in &self.read {
            match files.get_mut(key) {
                Some(Usage::Read(readers)) if *readers > 1 => *readers -= 1,
                _ => {
                    files.remove(key);
                }
            }
        }
    }
}

/// Gives every way to write a path the same key. It has to be the same before
/// a file exists, while it is there and after it is moved away, so the disk is
/// only asked about the folder.
#[derive(Default)]
struct Identify {
    folders: HashMap<PathBuf, PathBuf>,
}

impl Identify {
    fn key(&mut self, path: &Path) -> PathBuf {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
            return fold_case(&path);
        };
        let real = self
            .folders
            .entry(folder.to_path_buf())
            .or_insert_with(|| real_folder(folder));
        fold_case(&real.join(name))
    }
}

/// Follows links as far as the folder exists.
fn real_folder(folder: &Path) -> PathBuf {
    let mut missing: Vec<&OsStr> = Vec::new();
    let mut existing = folder;
    loop {
        if let Ok(mut real) = existing.canonicalize() {
            real.extend(missing.iter().rev());
            return real;
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                missing.push(name);
                existing = parent;
            }
            _ => return folder.to_path_buf(),
        }
    }
}

/// These systems take `A.jpg` and `a.jpg` for the same file.
fn fold_case(path: &Path) -> PathBuf {
    if cfg!(any(windows, target_os = "macos")) {
        PathBuf::from(path.to_string_lossy().to_lowercase())
    } else {
        path.to_path_buf()
    }
}

/// The claims of a job, one per item, so that each file is free as soon as
/// the job is done with it.
#[derive(Default)]
pub struct ItemClaims(Mutex<HashMap<usize, Vec<FileClaim>>>);

impl ItemClaims {
    pub fn new(claims: HashMap<usize, FileClaim>) -> Self {
        let each = claims.into_iter().map(|(item, claim)| (item, vec![claim]));
        Self(Mutex::new(each.collect()))
    }

    /// One more for an item that already has its own.
    pub fn add(&self, item: usize, claim: FileClaim) {
        self.held().entry(item).or_default().push(claim);
    }

    pub fn release(&self, item: usize) {
        self.held().remove(&item);
    }

    pub fn release_all(&self) {
        self.held().clear();
    }

    fn held(&self) -> MutexGuard<'_, HashMap<usize, Vec<FileClaim>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: [&Path; 0] = [];

    #[test]
    fn a_file_that_is_written_belongs_to_one() {
        let dir = tempfile::tempdir().unwrap();
        let (video, other) = (dir.path().join("a.mp4"), dir.path().join("b.mp4"));
        let locks = FileLocks::default();

        let claim = locks.claim(&NONE, &[video.as_path()]).unwrap();
        let refused = locks.claim(&NONE, &[other.as_path(), &video]);
        assert_eq!(refused.err(), Some(FileInUse(video.clone())));
        assert!(locks.claim(&[video.as_path()], &NONE).is_err());
        // A claim that fails leaves nothing behind.
        assert!(!locks.is_in_use(&other));

        drop(claim);
        assert!(!locks.is_in_use(&video));
    }

    #[test]
    fn readers_share_a_file_and_keep_writers_out_until_the_last_one_leaves() {
        let dir = tempfile::tempdir().unwrap();
        let video = dir.path().join("a.mp4");
        let locks = FileLocks::default();

        let first = locks.claim(&[&video], &[]).unwrap();
        let second = locks.claim(&[&video], &[]).unwrap();
        drop(first);
        assert!(locks.claim(&[], &[&video]).is_err());
        drop(second);
        assert!(locks.claim(&[], &[&video]).is_ok());
    }

    /// Converting `a.mp4` in place reads and writes the same file.
    #[test]
    fn a_claim_does_not_get_in_its_own_way() {
        let dir = tempfile::tempdir().unwrap();
        let video = dir.path().join("a.mp4");
        let locks = FileLocks::default();
        let claim = locks.claim(&[&video], &[&video, &video]).unwrap();
        assert!(locks.is_in_use(&video));
        drop(claim);
        assert!(!locks.is_in_use(&video));
    }

    #[test]
    fn the_same_file_is_recognised_however_it_is_written() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("trip")).unwrap();
        let locks = FileLocks::default();
        let plain = dir.path().join("a.mp4");
        let _claim = locks.claim(&[], &[&plain]).unwrap();

        assert!(locks.is_in_use(&dir.path().join("trip").join("..").join("a.mp4")));
        assert!(locks.is_in_use(&dir.path().canonicalize().unwrap().join("a.mp4")));
        if cfg!(windows) {
            assert!(locks.is_in_use(&dir.path().join("A.MP4")));
            let slashes = plain.to_string_lossy().replace('\\', "/");
            assert!(locks.is_in_use(Path::new(&slashes)));
        }
    }

    /// The output of a job is claimed before its folder exists.
    #[test]
    fn a_file_keeps_its_claim_when_it_or_its_folder_appear() {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("_optimized").join("deep").join("a.mp4");
        let locks = FileLocks::default();
        let _claim = locks.claim(&[], &[&output]).unwrap();
        std::fs::create_dir_all(output.parent().unwrap()).unwrap();
        assert!(locks.is_in_use(&output));
        std::fs::write(&output, b"done").unwrap();
        assert!(locks.is_in_use(&output));
    }
}

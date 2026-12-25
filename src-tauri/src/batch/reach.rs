//! Whether the disks of a job are there. A folder that does not answer says
//! nothing about its files, so its job waits instead of failing.

use super::runner::ItemPlan;
use crate::storage::{folder, Folder, Identity, Match};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};

/// A folder as it was when the job was added, to notice that its letter
/// belongs to another disk now.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KnownFolder {
    pub path: PathBuf,
    pub identity: Identity,
}

/// Those that some items need.
#[derive(Debug, Clone, Default)]
pub struct Folders {
    known: Vec<KnownFolder>,
    needed: BTreeMap<PathBuf, Need>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Need {
    /// Only its disk: the folder can be gone for good.
    Disk,
    /// It holds the originals.
    Itself,
}

impl Folders {
    pub fn of<'a>(plans: impl IntoIterator<Item = &'a ItemPlan>, known: &[KnownFolder]) -> Self {
        let mut needed = BTreeMap::new();
        for plan in plans {
            let (source, destination) = match plan {
                ItemPlan::Encode(plan) => (parent(&plan.input), parent(&plan.final_output)),
                ItemPlan::Cut(plan) => (parent(plan.source()), plan.folder()),
            };
            for (folder, need) in [(source, Need::Itself), (destination, Need::Disk)] {
                let most = needed.entry(folder).or_insert(need);
                *most = need.max(*most);
            }
        }
        let known = known.to_vec();
        Self { known, needed }
    }

    /// Reaches the disk. What is not there now is left out.
    pub fn remember(&self) -> Vec<KnownFolder> {
        let reached = self.needed.keys().filter_map(|path| {
            let identity = Folder::probe(path).ok()?.identity;
            let path = path.clone();
            Some(KnownFolder { path, identity })
        });
        reached.collect()
    }

    /// The first one that is not there. Can take long to answer.
    pub fn missing(&self) -> Option<PathBuf> {
        let mut needed = self.needed.iter();
        let missing = needed.find(|(path, need)| !self.is_there(path, **need));
        missing.map(|(path, _)| path.clone())
    }

    /// [`missing`](Self::missing) for whoever cannot wait for as long as it
    /// takes.
    pub fn ask(&self) -> Receiver<Option<PathBuf>> {
        let (sender, answer) = channel();
        let folders = self.clone();
        std::thread::spawn(move || sender.send(folders.missing()));
        answer
    }

    pub fn first(&self) -> PathBuf {
        let originals = self.needed.iter().find(|(_, need)| **need == Need::Itself);
        originals.map(|(path, _)| path.clone()).unwrap_or_default()
    }

    fn is_there(&self, path: &Path, need: Need) -> bool {
        #[cfg(test)]
        slow::wait(path);
        let Ok(found) = Folder::probe(path) else {
            let mut above = path.ancestors().skip(1);
            return need == Need::Disk && above.any(|folder| folder.read_dir().is_ok());
        };
        let before = self.known.iter().find(|folder| folder.path == path);
        before.is_none_or(|before| {
            let path = path.to_string_lossy();
            folder::compare(&path, &before.identity, &found) == Match::Same
        })
    }
}

fn parent(file: &Path) -> PathBuf {
    file.parent().unwrap_or(Path::new(".")).to_path_buf()
}

/// Disks that take long to answer, once, for tests.
#[cfg(test)]
pub mod slow {
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;
    use std::time::Duration;

    static ACTIVE: Mutex<Vec<(PathBuf, Duration)>> = Mutex::new(Vec::new());

    pub fn inject(path: &Path, answer: Duration) {
        ACTIVE.lock().unwrap().push((path.to_path_buf(), answer));
    }

    pub(super) fn wait(path: &Path) {
        let mut active = ACTIVE.lock().unwrap();
        let found = active.iter().position(|(slow, _)| slow == path);
        let answer = found.map(|index| active.remove(index).1);
        drop(active);
        std::thread::sleep(answer.unwrap_or_default());
    }
}

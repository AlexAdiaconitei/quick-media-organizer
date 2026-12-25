//! What the installed ffmpeg can do, remembered between runs.
//!
//! Finding out costs several processes and up to nine test encodes, so it only
//! happens when someone asks and there is no answer yet for this exact ffmpeg.

use crate::batch::FfmpegCapabilities;
use crate::video::FfmpegTools;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use tauri::{AppHandle, Runtime};

/// Raise it when the detection itself changes, so old answers are discarded.
const SCHEMA_VERSION: u32 = 1;

/// Tells one ffmpeg from another. The version is needed because launchers
/// (scoop, chocolatey) keep their path, size and date across updates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FfmpegIdentity {
    pub path: PathBuf,
    pub size: u64,
    pub modified_ms: u64,
    pub version: String,
}

pub struct Detection {
    pub capabilities: FfmpegCapabilities,
    /// False when a probe timed out. A busy driver looks like a missing GPU,
    /// and that must not be remembered past this run.
    pub conclusive: bool,
}

/// Where the answers come from: ffmpeg, or a stand-in under test.
pub trait CapabilitySource: Send + Sync {
    fn identify(&self) -> Result<FfmpegIdentity, String>;
    fn detect(&self) -> Result<Detection, String>;
    /// Forgets where the binaries are, so a new installation is found.
    fn forget_location(&self) {}
}

pub struct InstalledFfmpeg;

impl CapabilitySource for InstalledFfmpeg {
    fn identify(&self) -> Result<FfmpegIdentity, String> {
        FfmpegTools::locate()?.identity()
    }

    fn detect(&self) -> Result<Detection, String> {
        Ok(FfmpegTools::locate()?.detect_capabilities())
    }

    fn forget_location(&self) {
        crate::video::forget_binaries();
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Remembered {
    schema_version: u32,
    ffmpeg: FfmpegIdentity,
    capabilities: FfmpegCapabilities,
}

/// Calls block, possibly for seconds. Simultaneous callers share one
/// detection instead of starting their own.
pub struct CapabilityStore {
    file: PathBuf,
    source: Box<dyn CapabilitySource>,
    remembered: Mutex<Option<Remembered>>,
}

/// The only place that decides where the answers are kept.
pub fn capabilities_file<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    Ok(crate::app_paths::cache_dir(app)?.join("capabilities.json"))
}

impl CapabilityStore {
    pub fn new(file: PathBuf, source: Box<dyn CapabilitySource>) -> Self {
        Self {
            file,
            source,
            remembered: Mutex::new(None),
        }
    }

    pub fn get(&self) -> Result<FfmpegCapabilities, String> {
        self.answer(false)
    }

    /// Probes again even when the answer is known.
    pub fn redetect(&self) -> Result<FfmpegCapabilities, String> {
        self.answer(true)
    }

    /// Deletes what is on disk, unless it is being found out right now.
    pub fn delete_file(&self) {
        if let Ok(_idle) = self.remembered.try_lock() {
            let _ = fs::remove_file(&self.file);
        }
    }

    fn answer(&self, ignore_remembered: bool) -> Result<FfmpegCapabilities, String> {
        let mut remembered = self
            .remembered
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if ignore_remembered {
            self.source.forget_location();
        }
        let ffmpeg = self.source.identify()?;

        if !ignore_remembered {
            let known = remembered
                .take()
                .filter(|known| known.ffmpeg == ffmpeg)
                .or_else(|| read(&self.file).filter(|known| known.ffmpeg == ffmpeg));
            if let Some(known) = known {
                return Ok(remembered.insert(known).capabilities.clone());
            }
        }

        let detection = self.source.detect()?;
        let answer = Remembered {
            schema_version: SCHEMA_VERSION,
            ffmpeg,
            capabilities: detection.capabilities,
        };
        if detection.conclusive {
            // Losing the file only costs another detection.
            if let Err(error) = write(&self.file, &answer) {
                eprintln!("[QMO] Could not save capabilities.json: {error}");
            }
        }
        Ok(remembered.insert(answer).capabilities.clone())
    }
}

fn read(file: &Path) -> Option<Remembered> {
    let remembered: Remembered = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
    (remembered.schema_version == SCHEMA_VERSION).then_some(remembered)
}

fn write(file: &Path, answer: &Remembered) -> Result<(), String> {
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let content = serde_json::to_string_pretty(answer).map_err(|error| error.to_string())?;
    crate::storage::json::write_atomically(file, content.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    #[derive(Clone)]
    struct FakeFfmpeg {
        identity: FfmpegIdentity,
        conclusive: bool,
        detections: Arc<AtomicUsize>,
    }

    impl FakeFfmpeg {
        fn new() -> Self {
            Self {
                identity: FfmpegIdentity {
                    path: "C:/ffmpeg/bin/ffmpeg.exe".into(),
                    size: 100,
                    modified_ms: 5,
                    version: "ffmpeg version 9.0".into(),
                },
                conclusive: true,
                detections: Arc::default(),
            }
        }

        fn detections(&self) -> usize {
            self.detections.load(Ordering::SeqCst)
        }

        /// A store as a fresh process would create it.
        fn store(&self, dir: &Path) -> CapabilityStore {
            CapabilityStore::new(dir.join("capabilities.json"), Box::new(self.clone()))
        }
    }

    impl CapabilitySource for FakeFfmpeg {
        fn identify(&self) -> Result<FfmpegIdentity, String> {
            Ok(self.identity.clone())
        }

        fn detect(&self) -> Result<Detection, String> {
            self.detections.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(std::time::Duration::from_millis(50));
            Ok(Detection {
                capabilities: FfmpegCapabilities {
                    available: true,
                    ..FfmpegCapabilities::default()
                },
                conclusive: self.conclusive,
            })
        }
    }

    #[test]
    fn the_answer_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let ffmpeg = FakeFfmpeg::new();

        ffmpeg.store(dir.path()).get().unwrap();
        assert!(ffmpeg.store(dir.path()).get().unwrap().available);

        assert_eq!(ffmpeg.detections(), 1);
    }

    #[test]
    fn any_change_of_ffmpeg_is_detected_again() {
        let original = FakeFfmpeg::new().identity;
        let changes = [
            FfmpegIdentity {
                path: "D:/other/ffmpeg.exe".into(),
                ..original.clone()
            },
            FfmpegIdentity {
                size: 101,
                ..original.clone()
            },
            FfmpegIdentity {
                modified_ms: 6,
                ..original.clone()
            },
            FfmpegIdentity {
                version: "ffmpeg version 9.1".into(),
                ..original
            },
        ];
        for identity in changes {
            let dir = tempfile::tempdir().unwrap();
            let mut ffmpeg = FakeFfmpeg::new();
            ffmpeg.store(dir.path()).get().unwrap();
            ffmpeg.identity = identity.clone();
            ffmpeg.store(dir.path()).get().unwrap();
            assert_eq!(ffmpeg.detections(), 2, "missed {identity:?}");
        }
    }

    #[test]
    fn redetect_ignores_the_remembered_answer() {
        let dir = tempfile::tempdir().unwrap();
        let ffmpeg = FakeFfmpeg::new();
        let store = ffmpeg.store(dir.path());

        store.get().unwrap();
        store.redetect().unwrap();
        store.get().unwrap();

        assert_eq!(ffmpeg.detections(), 2);
    }

    #[test]
    fn a_probe_that_timed_out_is_not_remembered_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mut ffmpeg = FakeFfmpeg::new();
        ffmpeg.conclusive = false;
        let store = ffmpeg.store(dir.path());

        store.get().unwrap();
        store.get().unwrap();
        assert_eq!(ffmpeg.detections(), 1, "this run keeps the answer");

        ffmpeg.store(dir.path()).get().unwrap();
        assert_eq!(ffmpeg.detections(), 2, "the next one asks again");
    }

    #[test]
    fn simultaneous_callers_share_one_detection() {
        let dir = tempfile::tempdir().unwrap();
        let ffmpeg = FakeFfmpeg::new();
        let store = ffmpeg.store(dir.path());

        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| store.get().unwrap());
            }
        });

        assert_eq!(ffmpeg.detections(), 1);
    }

    #[test]
    fn an_unreadable_file_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("capabilities.json"), "{ truncated").unwrap();
        let ffmpeg = FakeFfmpeg::new();

        ffmpeg.store(dir.path()).get().unwrap();
        ffmpeg.store(dir.path()).get().unwrap();

        assert_eq!(ffmpeg.detections(), 1);
    }
}

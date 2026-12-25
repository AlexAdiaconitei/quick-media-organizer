//! Seeing a video in the window, whatever it is made of.
//!
//! The original is tried first, then the same video in an MP4, and at last a
//! light version. Only the webview can tell whether something plays, so it is
//! the one that asks for the next. All of it, the strip and the waveform
//! belong to the video on screen: there is one at a time, and what was being
//! made for it stops when another one takes its place.

mod cache;
mod copy;
pub mod desktop;
#[cfg(test)]
mod ffmpeg_tests;
mod light;
mod process;
mod source;
mod strip;
mod waveform;

use crate::batch::VideoBackendCapability;
use crate::encoder_gate::ENCODERS;
use crate::models::{VideoPreviewInfo, VideoPreviewMode};
use crate::video::{FfmpegTools, CANCELLED};
pub use cache::{delete_tree, key_for};
use cache::{mark_used, DiskCache, Lease};
use light::{Conditions, LightError, LightStatus, LightVersion};
use serde::Serialize;
use source::Source;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use strip::Strip;
pub use strip::StripFrame;
pub use waveform::Waveform;

pub const DEFAULT_CACHE_GB: u32 = 5;
const GIGABYTE: u64 = 1_000_000_000;
/// Strips and waveforms are tiny next to the copies.
const STRIPS_MAX_BYTES: u64 = 200_000_000;
/// For a strip, a waveform or a poster.
const SMALL_BYTES: u64 = 5_000_000;

const COPY: &str = ".mp4";
const LIGHT: &str = ".light";
const POSTER: &str = ".jpg";
const WAVEFORM: &str = ".wave.json";
const NO_PIECE: u64 = u64::MAX;

/// What happens with the video on screen while a copy of it is made.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PreviewUpdate {
    /// A frame to look at meanwhile.
    Poster {
        path: String,
    },
    /// The container is being changed. From 0 to 1.
    Copying {
        progress: f64,
    },
    /// This file can be played.
    Copied {
        path: String,
    },
    /// Pieces of the light version. They can be played as they arrive.
    Light {
        light: LightStatus,
        making: bool,
    },
    Failed {
        reason: PreviewFailure,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PreviewFailure {
    NoFfmpeg,
    NoSpace,
    Unreadable,
    Cancelled,
}

/// What the window hears about, always with the id it gave to the video.
pub enum PreviewEvent {
    Update(PreviewUpdate),
    Strip { index: usize, file: String },
}

type Tell = dyn Fn(&str, PreviewEvent) + Send + Sync;
type Backends = dyn Fn() -> Vec<VideoBackendCapability> + Send + Sync;

pub struct VideoPreviews {
    shared: Arc<Shared>,
    current: Mutex<Option<Arc<Session>>>,
}

struct Shared {
    previews: Arc<DiskCache>,
    strips: Arc<DiskCache>,
    tell: Box<Tell>,
    backends: Box<Backends>,
    /// Whoever is making a copy, a strip or a waveform. A video that comes
    /// back must not find the one before still writing the same files.
    copying: Mutex<()>,
    drawing: Mutex<()>,
    listening: Mutex<()>,
}

/// The video on screen.
struct Session {
    id: String,
    path: PathBuf,
    /// Missing if the file could not be read.
    key: Option<String>,
    closed: AtomicBool,
    /// Goes up to end the copy being made, and only that one.
    attempt: AtomicU64,
    wanted_piece: AtomicU64,
    piece_seconds: OnceLock<f64>,
    source: OnceLock<Result<Source, String>>,
    /// It may be asked for twice at once.
    drawing_poster: Mutex<()>,
    _leases: Vec<Lease>,
}

impl Session {
    fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }

    /// Read once. Everything that is made needs it.
    fn source(&self, tools: &FfmpegTools) -> Result<&Source, String> {
        let source = self
            .source
            .get_or_init(|| Source::read(tools, &self.path))
            .as_ref();
        source.map_err(Clone::clone)
    }
}

impl VideoPreviews {
    pub fn new(
        cache_dir: &Path,
        limit_gb: u32,
        backends: impl Fn() -> Vec<VideoBackendCapability> + Send + Sync + 'static,
        tell: impl Fn(&str, PreviewEvent) + Send + Sync + 'static,
    ) -> Self {
        let limit = u64::from(limit_gb) * GIGABYTE;
        Self {
            shared: Arc::new(Shared {
                previews: DiskCache::new(cache_dir.join("previews"), limit),
                strips: DiskCache::new(cache_dir.join("filmstrips"), STRIPS_MAX_BYTES),
                tell: Box::new(tell),
                backends: Box::new(backends),
                copying: Mutex::default(),
                drawing: Mutex::default(),
                listening: Mutex::default(),
            }),
            current: Mutex::default(),
        }
    }

    pub fn set_limit(&self, gigabytes: u32) {
        let limit = u64::from(gigabytes) * GIGABYTE;
        self.shared.previews.set_limit(limit);
    }

    /// Leaves what belongs to the video on screen, and to any other whose
    /// copy is still being made.
    pub fn clear_cache(&self) {
        self.shared.previews.clear();
        self.shared.strips.clear();
    }

    /// What to try first. A copy made earlier means that the original did not
    /// play.
    ///
    /// Without HEVC in the webview many originals fail, so the first frame is
    /// made meanwhile instead of after.
    pub fn open(&self, id: String, path: &Path, hevc: bool) -> VideoPreviewInfo {
        self.close_all();
        let previews = &self.shared.previews;
        let key = key_for(path).ok();
        // Before looking, so that nothing disappears in between.
        let leases = key
            .iter()
            .flat_map(|key| [previews, &self.shared.strips].map(|cache| cache.lease(key)));
        let session = Arc::new(Session {
            id,
            path: path.to_path_buf(),
            _leases: leases.collect(),
            key,
            closed: AtomicBool::new(false),
            attempt: AtomicU64::new(0),
            wanted_piece: AtomicU64::new(NO_PIECE),
            piece_seconds: OnceLock::new(),
            source: OnceLock::new(),
            drawing_poster: Mutex::default(),
        });

        let mut info = VideoPreviewInfo {
            playback_path: path.to_string_lossy().into_owned(),
            poster_path: None,
            preview_mode: VideoPreviewMode::Native,
        };
        if let Some(key) = &session.key {
            let copy = previews.path(key, COPY);
            let poster = previews.path(key, POSTER);
            if previews.path(key, LIGHT).is_dir() {
                info.preview_mode = VideoPreviewMode::Light;
            } else if copy.is_file() {
                mark_used(&copy);
                info.preview_mode = VideoPreviewMode::Proxy;
                info.playback_path = copy.to_string_lossy().into_owned();
            }
            info.poster_path = poster
                .is_file()
                .then(|| poster.to_string_lossy().into_owned());
        }
        // Two at the same time: the last one stays.
        if !hevc && info.poster_path.is_none() {
            let (shared, session) = (Arc::clone(&self.shared), Arc::clone(&session));
            std::thread::spawn(move || {
                if let Ok(tools) = FfmpegTools::locate() {
                    shared.poster(&tools, &session);
                }
            });
        }
        if let Some(previous) = self.current().replace(session) {
            previous.closed.store(true, Ordering::Relaxed);
        }
        info
    }

    pub fn fall_back(&self, id: &str, failed: VideoPreviewMode, hevc: bool) {
        let Some(session) = self.session(id) else {
            return;
        };
        let attempt = session.attempt.fetch_add(1, Ordering::Relaxed) + 1;
        let shared = Arc::clone(&self.shared);
        std::thread::spawn(move || {
            let copying = Copying {
                shared: &shared,
                session: &session,
                attempt,
            };
            if let Err(reason) = copying.next_after(failed, hevc) {
                // The window already knows that it closed it.
                if !session.is_closed() {
                    copying.tell(PreviewUpdate::Failed { reason });
                }
            }
        });
    }

    pub fn focus(&self, id: &str, seconds: f64) {
        let Some(session) = self.session(id) else {
            return;
        };
        if let Some(piece) = session.piece_seconds.get() {
            let piece = (seconds.max(0.0) / piece) as u64;
            session.wanted_piece.store(piece, Ordering::Relaxed);
        }
    }

    pub fn cancel(&self, id: &str) {
        if let Some(session) = self.session(id) {
            session.attempt.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn close(&self, id: &str) {
        let mut current = self.current();
        if current.as_ref().is_some_and(|session| session.id == id) {
            if let Some(session) = current.take() {
                session.closed.store(true, Ordering::Relaxed);
            }
        }
    }

    pub fn close_all(&self) {
        if let Some(session) = self.current().take() {
            session.closed.store(true, Ordering::Relaxed);
        }
    }

    pub fn filmstrip(&self, id: &str) -> Result<Vec<StripFrame>, String> {
        let Some((session, key)) = self.session(id).and_then(with_key) else {
            return Ok(Vec::new());
        };
        let tools = FfmpegTools::locate()?;
        let duration = session.source(&tools)?.duration;
        let dir = self.shared.strips.path(&key, "");
        let strip = Strip::new(dir, duration);
        let frames = strip.frames();
        if frames.iter().any(|frame| frame.file.is_none()) {
            let shared = Arc::clone(&self.shared);
            std::thread::spawn(move || {
                let _turn = lock(&shared.drawing);
                if session.is_closed() || !shared.strips.make_room(SMALL_BYTES) {
                    return;
                }
                let made = strip.make(
                    &tools,
                    &session.path,
                    &|| session.is_closed(),
                    &|index, file| {
                        let file = file.to_string_lossy().into_owned();
                        (shared.tell)(&session.id, PreviewEvent::Strip { index, file });
                    },
                );
                if let Err(error) = made {
                    eprintln!("[QMO] Filmstrip: {error}");
                }
            });
        }
        Ok(frames)
    }

    pub fn waveform(&self, id: &str) -> Result<Option<Waveform>, String> {
        let Some((session, key)) = self.session(id).and_then(with_key) else {
            return Ok(None);
        };
        let file = self.shared.strips.path(&key, WAVEFORM);
        // A second request finds what the first one made.
        let _turn = lock(&self.shared.listening);
        if let Some(waveform) = Waveform::load(&file) {
            return Ok(Some(waveform));
        }
        if session.is_closed() {
            return Ok(None);
        }
        let tools = FfmpegTools::locate()?;
        let source = session.source(&tools)?;
        let waveform = if source.sound.is_none() {
            Waveform::silent()
        } else {
            let stop = || session.is_closed();
            match Waveform::measure(&tools, &session.path, source.duration, &stop) {
                Err(error) if error == CANCELLED => return Ok(None),
                measured => measured?,
            }
        };
        if self.shared.strips.make_room(SMALL_BYTES) {
            if let Err(error) = waveform.save(&file) {
                eprintln!("[QMO] Could not keep a waveform: {error}");
            }
        }
        Ok(Some(waveform))
    }

    fn current(&self) -> MutexGuard<'_, Option<Arc<Session>>> {
        lock(&self.current)
    }

    fn session(&self, id: &str) -> Option<Arc<Session>> {
        self.current().clone().filter(|session| session.id == id)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn with_key(session: Arc<Session>) -> Option<(Arc<Session>, String)> {
    let key = session.key.clone()?;
    Some((session, key))
}

impl Shared {
    /// The first frame, for whoever has nothing else to look at.
    fn poster(&self, tools: &FfmpegTools, session: &Session) {
        let Some(key) = &session.key else {
            return;
        };
        let poster = self.previews.path(key, POSTER);
        let _turn = lock(&session.drawing_poster);
        if !poster.is_file() {
            let stop = || session.is_closed();
            if strip::first_frame(tools, &session.path, 540, &poster, &stop).is_err() {
                return;
            }
        }
        let path = poster.to_string_lossy().into_owned();
        let update = PreviewUpdate::Poster { path };
        (self.tell)(&session.id, PreviewEvent::Update(update));
    }
}

/// One attempt at having something that plays.
struct Copying<'a> {
    shared: &'a Shared,
    session: &'a Session,
    attempt: u64,
}

impl Copying<'_> {
    fn tell(&self, update: PreviewUpdate) {
        (self.shared.tell)(&self.session.id, PreviewEvent::Update(update));
    }

    fn stopped(&self) -> bool {
        self.session.is_closed() || self.session.attempt.load(Ordering::Relaxed) != self.attempt
    }

    fn next_after(&self, failed: VideoPreviewMode, hevc: bool) -> Result<(), PreviewFailure> {
        let key = self
            .session
            .key
            .as_ref()
            .ok_or(PreviewFailure::Unreadable)?;
        let tools = FfmpegTools::locate().map_err(|_| PreviewFailure::NoFfmpeg)?;
        let _turn = lock(&self.shared.copying);
        if self.stopped() {
            return Err(PreviewFailure::Cancelled);
        }
        std::thread::scope(|scope| {
            // It waits for nothing: it is the first thing the user sees.
            scope.spawn(|| self.shared.poster(&tools, self.session));
            let source = self
                .session
                .source(&tools)
                .map_err(|_| PreviewFailure::Unreadable)?;
            let copy = self.shared.previews.path(key, COPY);
            if failed == VideoPreviewMode::Native && source.plays_in_mp4(hevc) {
                match self.copy(&tools, source, &copy) {
                    Ok(true) => return Ok(()),
                    Ok(false) => {}
                    Err(error) if error == CANCELLED => return Err(PreviewFailure::Cancelled),
                    Err(error) => eprintln!("[QMO] Preview copy: {error}"),
                }
            } else if failed == VideoPreviewMode::Proxy {
                // It did not help, and may be as large as the original.
                let _ = fs::remove_file(&copy);
            }
            self.light(&tools, key, source)
        })
    }

    /// False when the copy would take all the room there is for previews: the
    /// light version is much smaller.
    fn copy(&self, tools: &FfmpegTools, source: &Source, copy: &Path) -> Result<bool, String> {
        let previews = &self.shared.previews;
        let size = fs::metadata(&self.session.path).map_or(0, |meta| meta.len());
        if size > previews.limit() || !previews.make_room(size) {
            return Ok(false);
        }
        self.tell(PreviewUpdate::Copying { progress: 0.0 });
        let mut told = 0.0;
        copy::copy_to_mp4(
            tools,
            &self.session.path,
            source,
            copy,
            &|| self.stopped(),
            &mut |progress| {
                if progress - told >= 0.01 {
                    told = progress;
                    self.tell(PreviewUpdate::Copying { progress });
                }
            },
        )?;
        previews.prune(0);
        let path = copy.to_string_lossy().into_owned();
        self.tell(PreviewUpdate::Copied { path });
        Ok(true)
    }

    fn light(&self, tools: &FfmpegTools, key: &str, source: &Source) -> Result<(), PreviewFailure> {
        let previews = &self.shared.previews;
        let dir = previews.path(key, LIGHT);
        let mut light = LightVersion::open(dir, source).map_err(|error| {
            eprintln!("[QMO] Light preview: {error}");
            PreviewFailure::NoSpace
        })?;
        let status = light.status();
        let _ = self.session.piece_seconds.set(status.piece_seconds);
        let making = !light.is_complete();
        self.tell(PreviewUpdate::Light {
            light: status,
            making,
        });
        if !making {
            return Ok(());
        }

        if !previews.make_room(light.expected_bytes()) {
            return Err(PreviewFailure::NoSpace);
        }
        let conditions = Conditions {
            encoders: &ENCODERS,
            backends: &self.shared.backends,
            stop: &|| self.stopped(),
            wanted: &|| {
                let piece = self.session.wanted_piece.load(Ordering::Relaxed);
                u32::try_from(piece).ok()
            },
            has_room: &|| previews.disk_has_room(0),
        };
        let made = light.make(tools, &self.session.path, &conditions, &mut |status| {
            self.tell(PreviewUpdate::Light {
                light: status.clone(),
                making: true,
            });
        });
        previews.prune(0);
        match made {
            Ok(()) => {
                self.tell(PreviewUpdate::Light {
                    light: light.status(),
                    making: false,
                });
                Ok(())
            }
            Err(LightError::Cancelled) => Err(PreviewFailure::Cancelled),
            Err(LightError::NoSpace) => Err(PreviewFailure::NoSpace),
            Err(LightError::Failed(error)) => {
                eprintln!("[QMO] Light preview: {error}");
                Err(PreviewFailure::Unreadable)
            }
        }
    }
}

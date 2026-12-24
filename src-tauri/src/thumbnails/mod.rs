//! Small images of the user's files, made in the background.
//!
//! The window says which files are in sight, all of them every time, and gets
//! each thumbnail in a `thumbnail-ready` event. What is not in the latest list
//! is dropped, so scrolling through thousands of files only costs the ones
//! where the user stops.

mod cache;
pub mod heif;
mod render;

use cache::ImageCache;
pub use render::Failure;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

const MAX_WORKERS: usize = 4;
/// Of those, how many may run ffmpeg: it competes with playback and jobs.
const MAX_FFMPEG: usize = 2;
const THUMBNAILS_MAX_BYTES: u64 = 500_000_000;
const FULL_SIZE_MAX_BYTES: u64 = 1_000_000_000;

pub const READY_EVENT: &str = "thumbnail-ready";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ThumbnailRequest {
    /// Chosen by the window, and different once the file changes.
    pub key: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ThumbnailResult {
    pub key: String,
    pub file: Option<PathBuf>,
    /// `unreadable` or `noFfmpeg`.
    pub error: Option<&'static str>,
}

type Render = dyn Fn(&Path, &AtomicBool) -> Result<PathBuf, Failure> + Send + Sync;
type Deliver = dyn Fn(ThumbnailResult) + Send + Sync;

pub struct Thumbnails {
    queue: Arc<Queue>,
}

struct Queue {
    render: Box<Render>,
    deliver: Box<Deliver>,
    max_workers: usize,
    progress: Mutex<Progress>,
}

#[derive(Default)]
struct Progress {
    workers: usize,
    waiting: VecDeque<ThumbnailRequest>,
    running: HashMap<String, Running>,
}

struct Running {
    cancel: Arc<AtomicBool>,
    uses_ffmpeg: bool,
}

impl Thumbnails {
    pub fn new(
        cache_dir: &Path,
        deliver: impl Fn(ThumbnailResult) + Send + Sync + 'static,
    ) -> Self {
        let cache = ImageCache::new(cache_dir.join("thumbnails"), THUMBNAILS_MAX_BYTES);
        let processors = std::thread::available_parallelism().map_or(2, usize::from);
        Self::with(
            (processors / 2).clamp(1, MAX_WORKERS),
            move |source, cancel| cache.get_or_render(source, || render::thumbnail(source, cancel)),
            deliver,
        )
    }

    fn with(
        max_workers: usize,
        render: impl Fn(&Path, &AtomicBool) -> Result<PathBuf, Failure> + Send + Sync + 'static,
        deliver: impl Fn(ThumbnailResult) + Send + Sync + 'static,
    ) -> Self {
        Self {
            queue: Arc::new(Queue {
                render: Box::new(render),
                deliver: Box::new(deliver),
                max_workers,
                progress: Mutex::default(),
            }),
        }
    }

    /// Replaces everything asked for before. The first ones are made first.
    pub fn request(&self, wanted: Vec<ThumbnailRequest>) {
        let mut progress = self.queue.progress();
        for (key, running) in &progress.running {
            if !wanted.iter().any(|request| request.key == *key) {
                running.cancel.store(true, Ordering::Relaxed);
            }
        }
        // One being cancelled does not count: it has to start again.
        progress.waiting = wanted
            .into_iter()
            .filter(|request| {
                progress
                    .running
                    .get(&request.key)
                    .is_none_or(|running| running.cancel.load(Ordering::Relaxed))
            })
            .collect();

        let missing = progress
            .waiting
            .len()
            .min(self.queue.max_workers.saturating_sub(progress.workers));
        progress.workers += missing;
        drop(progress);
        for _ in 0..missing {
            let queue = Arc::clone(&self.queue);
            std::thread::spawn(move || queue.work());
        }
    }
}

impl Queue {
    fn progress(&self) -> MutexGuard<'_, Progress> {
        self.progress.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn work(&self) {
        while let Some((request, cancel)) = self.start_next() {
            // The formats come from anywhere, and a decoder that panics must
            // not take the worker with it.
            let result = catch_unwind(AssertUnwindSafe(|| {
                (self.render)(Path::new(&request.path), &cancel)
            }))
            .unwrap_or_else(|_| Err(Failure::Unreadable("The decoder failed.".into())));

            let cancelled = {
                let mut progress = self.progress();
                progress.running.remove(&request.key);
                cancel.load(Ordering::Relaxed)
            };
            if cancelled || result == Err(Failure::Cancelled) {
                continue;
            }
            let error = result.as_ref().err().map(Failure::key);
            (self.deliver)(ThumbnailResult {
                key: request.key,
                file: result.ok(),
                error,
            });
        }
    }

    /// `None` ends the worker. What it leaves waiting depends on something
    /// that is running, and whoever runs that comes back here afterwards.
    fn start_next(&self) -> Option<(ThumbnailRequest, Arc<AtomicBool>)> {
        let mut progress = self.progress();
        let ffmpeg_busy = progress
            .running
            .values()
            .filter(|running| running.uses_ffmpeg)
            .count()
            >= MAX_FFMPEG;
        let next = progress.waiting.iter().position(|request| {
            !progress.running.contains_key(&request.key)
                && !(ffmpeg_busy && render::needs_ffmpeg(Path::new(&request.path)))
        });
        let Some(request) = next.and_then(|index| progress.waiting.remove(index)) else {
            progress.workers -= 1;
            return None;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        progress.running.insert(
            request.key.clone(),
            Running {
                cancel: Arc::clone(&cancel),
                uses_ffmpeg: render::needs_ffmpeg(Path::new(&request.path)),
            },
        );
        Some((request, cancel))
    }
}

/// Photos the webview cannot draw, as JPEG for the large view.
pub struct FullSizePhotos {
    cache: ImageCache,
    latest: Mutex<Arc<AtomicBool>>,
}

impl FullSizePhotos {
    pub fn new(cache_dir: &Path) -> Self {
        Self {
            // A folder of its own: whoever cleans up the video previews next
            // to it does not know about these.
            cache: ImageCache::new(
                cache_dir.join("previews").join("photos"),
                FULL_SIZE_MAX_BYTES,
            ),
            latest: Mutex::default(),
        }
    }

    /// The file to show: `source` itself whenever the webview can draw it.
    /// There is one large view, so a new call cancels the previous one.
    pub fn resolve(&self, source: &Path) -> Result<PathBuf, Failure> {
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut latest = self.latest.lock().unwrap_or_else(PoisonError::into_inner);
            latest.store(true, Ordering::Relaxed);
            *latest = Arc::clone(&cancel);
        }
        if !render::needs_converting(source) {
            return Ok(source.to_path_buf());
        }
        self.cache
            .get_or_render(source, || render::full_size(source, &cancel))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Receiver, Sender};
    use std::time::Duration;

    const TIMEOUT: Duration = Duration::from_secs(10);
    const SOON: Duration = Duration::from_millis(100);

    /// A queue whose renders start and end when the test says so.
    struct Bench {
        thumbnails: Thumbnails,
        started: Receiver<Started>,
        results: Receiver<ThumbnailResult>,
    }

    struct Started {
        path: String,
        finish: Sender<Result<PathBuf, Failure>>,
    }

    impl Bench {
        fn new(max_workers: usize) -> Self {
            let (start, started) = channel();
            let (deliver, results) = channel();
            let render = move |path: &Path, cancel: &AtomicBool| {
                let (finish, finished) = channel();
                let path = path.to_string_lossy().into_owned();
                start.send(Started { path, finish }).unwrap();
                loop {
                    if cancel.load(Ordering::Relaxed) {
                        return Err(Failure::Cancelled);
                    }
                    if let Ok(result) = finished.recv_timeout(Duration::from_millis(1)) {
                        return result;
                    }
                }
            };
            Self {
                thumbnails: Thumbnails::with(max_workers, render, move |result| {
                    deliver.send(result).unwrap();
                }),
                started,
                results,
            }
        }

        fn request(&self, paths: &[&str]) {
            self.thumbnails.request(
                paths
                    .iter()
                    .map(|path| ThumbnailRequest {
                        key: format!("key of {path}"),
                        path: path.to_string(),
                    })
                    .collect(),
            );
        }

        fn next_started(&self) -> Started {
            self.started.recv_timeout(TIMEOUT).unwrap()
        }

        fn nothing_starts(&self) -> bool {
            self.started.recv_timeout(SOON).is_err()
        }
    }

    impl Started {
        fn finish(&self) {
            self.finish.send(Ok("done.jpg".into())).unwrap();
        }
    }

    #[test]
    fn the_first_ones_asked_for_are_made_first() {
        let bench = Bench::new(1);
        bench.request(&["a.jpg", "b.jpg", "c.jpg"]);
        let order: Vec<_> = (0..3)
            .map(|_| {
                let started = bench.next_started();
                started.finish();
                started.path
            })
            .collect();
        assert_eq!(order, ["a.jpg", "b.jpg", "c.jpg"]);
        let first = bench.results.recv_timeout(TIMEOUT).unwrap();
        assert_eq!(first.key, "key of a.jpg");
        assert_eq!(first.file, Some("done.jpg".into()));
    }

    #[test]
    fn what_goes_out_of_sight_is_dropped() {
        let bench = Bench::new(1);
        bench.request(&["a.jpg", "b.jpg", "c.jpg"]);
        assert_eq!(bench.next_started().path, "a.jpg");

        bench.request(&["x.jpg"]);

        let next = bench.next_started();
        assert_eq!(next.path, "x.jpg");
        next.finish();
        assert_eq!(
            bench.results.recv_timeout(TIMEOUT).unwrap().key,
            "key of x.jpg"
        );
        assert!(bench.nothing_starts());
    }

    #[test]
    fn what_stays_in_sight_is_not_started_twice() {
        let bench = Bench::new(4);
        bench.request(&["a.jpg"]);
        let running = bench.next_started();
        bench.request(&["a.jpg", "b.jpg"]);
        assert_eq!(bench.next_started().path, "b.jpg");
        assert!(bench.nothing_starts());
        running.finish();
        assert_eq!(
            bench.results.recv_timeout(TIMEOUT).unwrap().key,
            "key of a.jpg"
        );
    }

    #[test]
    fn what_comes_back_into_sight_is_made() {
        let bench = Bench::new(1);
        bench.request(&["a.jpg"]);
        bench.next_started();
        bench.request(&[]);
        bench.request(&["a.jpg"]);
        bench.next_started().finish();
        assert_eq!(
            bench.results.recv_timeout(TIMEOUT).unwrap().key,
            "key of a.jpg"
        );
    }

    #[test]
    fn videos_do_not_take_every_worker() {
        let bench = Bench::new(4);
        bench.request(&["1.mp4", "2.mp4", "3.mp4", "4.heic", "photo.jpg"]);
        let started = [
            bench.next_started(),
            bench.next_started(),
            bench.next_started(),
        ];
        let mut paths: Vec<_> = started
            .iter()
            .map(|started| started.path.as_str())
            .collect();
        paths.sort_unstable();
        assert_eq!(paths, ["1.mp4", "2.mp4", "photo.jpg"]);
        assert!(bench.nothing_starts());

        started.iter().for_each(Started::finish);
        bench.next_started().finish();
        bench.next_started().finish();
        assert_eq!(
            (0..5)
                .filter(|_| bench.results.recv_timeout(TIMEOUT).is_ok())
                .count(),
            5
        );
    }

    #[test]
    fn a_failure_is_reported_once_and_the_rest_go_on() {
        let bench = Bench::new(1);
        bench.request(&["bad.jpg", "good.jpg"]);
        let bad = bench.next_started();
        bad.finish
            .send(Err(Failure::Unreadable("broken".into())))
            .unwrap();
        bench.next_started().finish();

        let failed = bench.results.recv_timeout(TIMEOUT).unwrap();
        assert_eq!((failed.file, failed.error), (None, Some("unreadable")));
        assert_eq!(bench.results.recv_timeout(TIMEOUT).unwrap().error, None);
        assert!(bench.nothing_starts());
    }

    #[test]
    fn a_decoder_that_panics_counts_as_a_failure() {
        let (deliver, results) = channel();
        let thumbnails = Thumbnails::with(
            1,
            |path, _| {
                assert!(path != Path::new("bad.jpg"), "as a broken decoder would");
                Ok("done.jpg".into())
            },
            move |result| deliver.send(result).unwrap(),
        );
        thumbnails.request(
            ["bad.jpg", "good.jpg"]
                .map(|path| ThumbnailRequest {
                    key: path.into(),
                    path: path.into(),
                })
                .to_vec(),
        );
        assert_eq!(
            results.recv_timeout(TIMEOUT).unwrap().error,
            Some("unreadable")
        );
        assert_eq!(results.recv_timeout(TIMEOUT).unwrap().error, None);
    }

    #[test]
    fn a_photo_the_webview_can_draw_is_used_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let photos = FullSizePhotos::new(dir.path());
        let source = Path::new("photo.jpg");
        assert_eq!(photos.resolve(source), Ok(source.into()));
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_heic_is_converted_once_for_the_large_view() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("photo.heic");
        std::fs::write(&source, heif::TILED).unwrap();
        let photos = FullSizePhotos::new(&dir.path().join("cache"));
        let Ok(shown) = photos.resolve(&source) else {
            eprintln!("not decoded: ffmpeg is missing or cannot join tiles");
            return;
        };
        let made = std::fs::metadata(&shown).unwrap().modified().unwrap();
        assert_eq!(image::image_dimensions(&shown).unwrap(), (2048, 1400));
        assert_eq!(photos.resolve(&source), Ok(shown.clone()));
        assert_eq!(std::fs::metadata(&shown).unwrap().modified().unwrap(), made);
    }
}

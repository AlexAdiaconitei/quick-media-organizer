//! Previews of real files, with the ffmpeg of this computer.

use super::light::{Conditions, LightStatus, LightVersion, TIME_OFFSET};
use super::source::Source;
use super::*;
use crate::encoder_gate::EncoderGate;
use std::cell::{Cell, RefCell};
use std::process::Command;
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

const PATIENCE: Duration = Duration::from_secs(60);

fn ffmpeg(args: &[&str], output: &Path) -> bool {
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args(args)
        .arg(output)
        .status();
    let made = status.is_ok_and(|status| status.success());
    if !made {
        eprintln!("skipping: ffmpeg not installed");
    }
    made
}

/// `seconds` of moving picture with sound.
fn clip(path: &Path, seconds: u32, codec: &[&str]) -> bool {
    let picture = format!("testsrc2=size=320x180:rate=30000/1001:duration={seconds}");
    let sound = format!("sine=frequency=440:duration={seconds}");
    let mut args = vec!["-f", "lavfi", "-i", &picture, "-f", "lavfi", "-i", &sound];
    args.extend(codec);
    ffmpeg(&args, path)
}

const MPEG4: [&str; 4] = ["-c:v", "mpeg4", "-c:a", "aac"];
const H264: [&str; 6] = ["-c:v", "libx264", "-preset", "ultrafast", "-c:a", "ac3"];

struct Window {
    previews: VideoPreviews,
    events: Receiver<(String, PreviewEvent)>,
}

impl Window {
    fn new(cache: &Path) -> Self {
        let (sender, events) = channel();
        let sender = Mutex::new(sender);
        let previews = VideoPreviews::new(cache, 5, Vec::new, move |id, event| {
            let _ = lock(&sender).send((id.to_string(), event));
        });
        Self { previews, events }
    }

    fn update(&self) -> PreviewUpdate {
        loop {
            match self
                .events
                .recv_timeout(PATIENCE)
                .expect("nothing happened")
            {
                (_, PreviewEvent::Update(PreviewUpdate::Poster { .. })) => {}
                (_, PreviewEvent::Update(update)) => return update,
                _ => {}
            }
        }
    }

    fn until_light_is_done(&self) -> LightStatus {
        loop {
            match self.update() {
                PreviewUpdate::Light {
                    light,
                    making: false,
                } => return light,
                PreviewUpdate::Light { .. } => {}
                other => panic!("{other:?}"),
            }
        }
    }
}

/// Times of the packets of a piece, as the player will see them.
fn packets(light: &LightStatus, piece: u32, stream: &str) -> Vec<f64> {
    let dir = Path::new(&light.dir);
    let header = light.headers.iter().rfind(|&&header| header <= piece);
    let mut bytes = fs::read(dir.join(format!("init_{:05}.mp4", header.unwrap()))).unwrap();
    bytes.extend(fs::read(dir.join(format!("{piece:05}.m4s"))).unwrap());
    let joined = dir.with_extension(format!("{piece}.{stream}.mp4"));
    fs::write(&joined, bytes).unwrap();
    let output = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", stream])
        .args(["-show_entries", "packet=pts_time", "-of", "csv=p=0"])
        .arg(&joined)
        .output()
        .unwrap();
    fs::remove_file(&joined).unwrap();
    let mut times: Vec<f64> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.split(',').next()?.trim().parse::<f64>().ok())
        .map(|time| time - TIME_OFFSET)
        .collect();
    times.sort_by(f64::total_cmp);
    times
}

fn assert_gapless(light: &LightStatus, seconds: f64) {
    let frame = 1001.0 / 30_000.0;
    let mut expected = 0.0;
    for piece in 0..light.pieces {
        let frames = packets(light, piece, "v");
        let start = f64::from(piece) * light.piece_seconds;
        assert!(
            (frames[0] - start).abs() < 0.002,
            "piece {piece} starts at {}",
            frames[0]
        );
        for time in frames {
            assert!(
                (time - expected).abs() < 0.002,
                "{time} instead of {expected}"
            );
            expected += frame;
        }
        let sound = packets(light, piece, "a")[0];
        assert!(
            (sound - start).abs() < 0.05,
            "piece {piece} sounds at {sound}"
        );
    }
    assert!((expected - seconds).abs() < 0.1, "it lasts {expected}");
}

#[test]
fn what_the_webview_cannot_decode_gets_a_light_version_and_is_reused() {
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("old.avi");
    if !clip(&video, 10, &MPEG4) {
        return;
    }
    let window = Window::new(&dir.path().join("cache"));
    let info = window.previews.open("a".into(), &video, true);
    assert_eq!(info.preview_mode, VideoPreviewMode::Native);
    assert_eq!(info.playback_path, video.to_string_lossy());

    window
        .previews
        .fall_back("a", VideoPreviewMode::Native, true);
    let light = window.until_light_is_done();
    assert_eq!((light.pieces, &light.ready[..]), (3, &[(0, 3)][..]));
    assert_gapless(&light, 10.0);

    // Also after renaming it, which is what this app does all day.
    let renamed = dir.path().join("Beach.avi");
    fs::rename(&video, &renamed).unwrap();
    let info = window.previews.open("b".into(), &renamed, true);
    assert_eq!(info.preview_mode, VideoPreviewMode::Light);
    assert!(info.poster_path.is_some());
    window
        .previews
        .fall_back("b", VideoPreviewMode::Light, true);
    assert_eq!(window.until_light_is_done(), light);
}

#[test]
fn a_container_is_changed_without_touching_the_picture() {
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("camera.mts");
    if !clip(
        &video,
        3,
        &[&H264[..], &["-pix_fmt", "yuv420p", "-f", "mpegts"]].concat(),
    ) {
        return;
    }
    let window = Window::new(&dir.path().join("cache"));
    window.previews.open("a".into(), &video, true);
    window
        .previews
        .fall_back("a", VideoPreviewMode::Native, false);
    let copy = loop {
        match window.update() {
            PreviewUpdate::Copied { path } => break PathBuf::from(path),
            PreviewUpdate::Copying { .. } => {}
            other => panic!("{other:?}"),
        }
    };
    let copied = Source::read(&FfmpegTools::locate().unwrap(), &copy).unwrap();
    assert_eq!(copied.codec, "h264");
    // AC-3 would not be heard.
    assert_eq!(copied.sound.as_deref(), Some("aac"));
    let info = window.previews.open("b".into(), &video, true);
    assert_eq!(info.preview_mode, VideoPreviewMode::Proxy);

    // The webview refuses that one too.
    window
        .previews
        .fall_back("b", VideoPreviewMode::Proxy, false);
    window.until_light_is_done();
    assert!(!copy.exists());
}

#[test]
fn a_file_that_is_not_a_video_ends_in_an_explanation() {
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("broken.mp4");
    fs::write(&video, "not a video").unwrap();
    if FfmpegTools::locate().is_err() {
        return;
    }
    let window = Window::new(&dir.path().join("cache"));
    window.previews.open("a".into(), &video, true);
    window
        .previews
        .fall_back("a", VideoPreviewMode::Native, false);
    let reason = PreviewFailure::Unreadable;
    assert_eq!(window.update(), PreviewUpdate::Failed { reason });
}

/// Interrupted at every turn: by a job, by the user looking further on, and by
/// a rename.
#[test]
fn pieces_made_at_different_times_fit_together() {
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("long.avi");
    if !clip(&video, 60, &MPEG4) {
        return;
    }
    let tools = FfmpegTools::locate().unwrap();
    let source = Source::read(&tools, &video).unwrap();
    let mut light = LightVersion::open(dir.path().join("light"), &source).unwrap();
    let encoders = EncoderGate::new();
    let job = RefCell::new(None);
    let wanted = Cell::new(None);
    let conditions = Conditions {
        encoders: &encoders,
        backends: &Vec::new,
        stop: &|| false,
        wanted: &|| wanted.get(),
        has_room: &|| true,
    };
    let mut seen = Vec::new();
    light
        .make(&tools, &video, &conditions, &mut |status| {
            seen.push(status.ready.clone());
            match seen.len() {
                1 => {
                    wanted.set(Some(9));
                    *job.borrow_mut() = Some(encoders.job(true));
                }
                3 => *job.borrow_mut() = None,
                4 => drop(crate::readers::hold(&video)),
                _ => {}
            }
        })
        .unwrap();
    let status = light.status();
    assert!(light.is_complete());
    assert!(
        seen.iter().any(|ready| ready.len() == 2 && ready[1].0 == 9),
        "it did not jump to where the user was: {seen:?}"
    );
    assert!(status.headers.len() > 1);
    assert_gapless(&status, 60.0);
}

#[test]
fn a_cancelled_light_version_goes_on_where_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("long.avi");
    if !clip(&video, 40, &MPEG4) {
        return;
    }
    let window = Window::new(&dir.path().join("cache"));
    window.previews.open("a".into(), &video, true);
    window
        .previews
        .fall_back("a", VideoPreviewMode::Native, false);
    loop {
        match window.update() {
            PreviewUpdate::Light { light, .. } if !light.ready.is_empty() => break,
            PreviewUpdate::Light { .. } => {}
            other => panic!("{other:?}"),
        }
    }
    window.previews.cancel("a");
    let reason = PreviewFailure::Cancelled;
    while window.update() != (PreviewUpdate::Failed { reason }) {}

    window
        .previews
        .fall_back("a", VideoPreviewMode::Native, false);
    let PreviewUpdate::Light { light, .. } = window.update() else {
        panic!("it did not start with what there was");
    };
    assert!(!light.ready.is_empty());
    assert_gapless(&window.until_light_is_done(), 40.0);
}

/// Windows refuses to rename a file that is open.
#[test]
fn a_video_can_be_renamed_while_its_preview_is_being_made() {
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("long.avi");
    if !clip(&video, 60, &MPEG4) {
        return;
    }
    let window = Window::new(&dir.path().join("cache"));
    window.previews.open("a".into(), &video, true);
    window.previews.filmstrip("a").unwrap();
    window
        .previews
        .fall_back("a", VideoPreviewMode::Native, false);
    while !matches!(window.update(), PreviewUpdate::Light { light, .. } if !light.ready.is_empty())
    {
    }
    let renamed = dir.path().join("renamed.avi");
    crate::fs_util::rename_new(&video, &renamed).unwrap();
    assert!(renamed.is_file());
}

#[test]
fn another_video_stops_what_was_being_made() {
    let dir = tempfile::tempdir().unwrap();
    let (first, second) = (dir.path().join("a.avi"), dir.path().join("b.avi"));
    if !clip(&first, 60, &MPEG4) {
        return;
    }
    fs::write(&second, "another").unwrap();
    let window = Window::new(&dir.path().join("cache"));
    window.previews.open("a".into(), &first, true);
    window.previews.filmstrip("a").unwrap();
    window
        .previews
        .fall_back("a", VideoPreviewMode::Native, false);
    window.update();
    window.previews.open("b".into(), &second, true);
    // Whoever was working lets go of its turn within a moment.
    let start = std::time::Instant::now();
    drop(lock(&window.previews.shared.copying));
    drop(lock(&window.previews.shared.drawing));
    assert!(start.elapsed() < Duration::from_secs(5));
    while window.events.try_recv().is_ok() {}
    std::thread::sleep(Duration::from_millis(300));
    assert!(window.events.try_recv().is_err(), "it was still working");
    assert_eq!(window.previews.waveform("a").unwrap(), None);
}

#[test]
fn the_strip_and_the_waveform_are_made_once() {
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("clip.mkv");
    if !clip(&video, 5, &H264) {
        return;
    }
    let window = Window::new(&dir.path().join("cache"));
    window.previews.open("a".into(), &video, true);
    let frames = window.previews.filmstrip("a").unwrap();
    assert_eq!(frames.len(), 20);
    assert!(frames.iter().all(|frame| frame.file.is_none()));
    let mut made: Vec<usize> = (0..20)
        .map(|_| match window.events.recv_timeout(PATIENCE).unwrap() {
            (_, PreviewEvent::Strip { index, .. }) => index,
            _ => panic!("only the strip was asked for"),
        })
        .collect();
    made.sort_unstable();
    assert_eq!(made, (0..20).collect::<Vec<_>>());
    let again = window.previews.filmstrip("a").unwrap();
    assert!(again.iter().all(|frame| frame.file.is_some()));

    let waveform = window.previews.waveform("a").unwrap().unwrap();
    assert_eq!(waveform.peak_ms, 50.0);
    assert!((99..=102).contains(&waveform.peaks.len()));
    assert!(waveform.peaks[50] > 10);
    let kept = dir.path().join("cache/filmstrips");
    assert!(fs::read_dir(kept).unwrap().count() == 2);
    assert_eq!(window.previews.waveform("a").unwrap(), Some(waveform));
}

#[test]
fn without_hevc_the_first_frame_does_not_wait_for_a_failure() {
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("clip.mkv");
    if !clip(&video, 2, &H264) {
        return;
    }
    let window = Window::new(&dir.path().join("cache"));
    window.previews.open("a".into(), &video, false);
    let (id, event) = window.events.recv_timeout(PATIENCE).unwrap();
    let PreviewEvent::Update(PreviewUpdate::Poster { path }) = event else {
        panic!("only the poster was expected");
    };
    assert_eq!(id, "a");
    assert!(Path::new(&path).is_file());
}

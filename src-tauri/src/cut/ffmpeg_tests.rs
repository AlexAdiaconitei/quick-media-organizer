//! The cut engine against a real ffmpeg. Skipped when it is not installed.

use super::*;
use crate::batch::{AudioMode, HardwareAcceleration};
use crate::video::{find_binary, no_window_command};
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};

const TESTSRC: &str = "testsrc=size=320x180:rate=30:duration=30";
/// A keyframe every 10 s, with reordered frames.
const H264: &[&str] = &[
    "-c:v",
    "libx264",
    "-preset",
    "veryfast",
    "-bf",
    "3",
    "-g",
    "300",
    "-keyint_min",
    "300",
    "-sc_threshold",
    "0",
    "-pix_fmt",
    "yuv420p",
];

/// What the joined `pieces` of `source` should look like.
fn expected<'a>(source: &'a SourceInfo, pieces: &[(f64, f64)]) -> Expected<'a> {
    Expected {
        source,
        pieces: pieces.to_vec(),
        audio: &[1],
    }
}

struct Fixture {
    dir: tempfile::TempDir,
    video: PathBuf,
    tools: FfmpegTools,
    cancel: AtomicBool,
}

fn ffmpeg(args: &[&str], output: &Path) {
    let result = no_window_command(&find_binary("ffmpeg").unwrap())
        .args(["-v", "error", "-y"])
        .args(args)
        .arg(output)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

impl Fixture {
    /// `None` without ffmpeg.
    fn new(name: &str, args: &[&str]) -> Option<Self> {
        let Ok(tools) = FfmpegTools::locate() else {
            eprintln!("skipping: ffmpeg not installed");
            return None;
        };
        let dir = tempfile::tempdir().unwrap();
        let video = dir.path().join(name);
        ffmpeg(args, &video);
        filetime::set_file_mtime(&video, filetime::FileTime::from_unix_time(1_700_000_000, 0))
            .unwrap();
        Some(Self {
            dir,
            video,
            tools,
            cancel: AtomicBool::new(false),
        })
    }

    /// H.264 with one audio track.
    fn plain(name: &str) -> Option<Self> {
        let sine = ["-f", "lavfi", "-i", "sine=duration=30", "-c:a", "aac"];
        Self::new(
            name,
            &[&["-f", "lavfi", "-i", TESTSRC], &sine[..], H264].concat(),
        )
    }

    /// The same streams in another container or with other flags.
    fn derive(mut self, name: &str, before: &[&str], after: &[&str]) -> Self {
        let source = self.video.to_string_lossy().into_owned();
        self.video = self.dir.path().join(name);
        ffmpeg(
            &[before, &["-i", &source, "-map", "0", "-c", "copy"], after].concat(),
            &self.video,
        );
        fs::remove_file(source).unwrap();
        self
    }

    fn request(&self, seconds: &[(f64, f64)]) -> CutRequest {
        CutRequest {
            source: self.video.to_string_lossy().into_owned(),
            keep: seconds
                .iter()
                .map(|&(start, end)| KeepRange {
                    start_ms: to_ms(start),
                    end_ms: to_ms(end),
                    name: None,
                })
                .collect(),
            any_order: false,
            drop_audio: false,
            output: CutOutput::Joined,
            precision: CutPrecision::Keyframe,
            destination: CutDestination::Sibling,
        }
    }

    fn cut_with(
        &self,
        request: &CutRequest,
        on_progress: &(dyn Fn(f32) + Sync),
    ) -> Result<CutReport, CutError> {
        prepare(
            request,
            &CutContext {
                tools: &self.tools,
                video_backends: &|| Ok(Vec::new()),
                backup_dir: &self.dir.path().join("backups"),
                temp_tag: "",
                cancel: &self.cancel,
                on_progress,
            },
        )?
        .publish()
    }

    fn cut(&self, request: &CutRequest) -> CutReport {
        self.cut_with(request, &|_| {}).unwrap()
    }

    fn hash(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        fs::read(&self.video).unwrap().hash(&mut hasher);
        hasher.finish()
    }

    fn files(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// Cuts, and checks what every fast cut must satisfy with independent
    /// measurements: length, common start, playback and an intact original.
    fn check(&self, seconds: &[(f64, f64)], expected_seconds: f64) -> (PathBuf, SourceInfo) {
        let before = self.hash();
        let report = self.cut(&self.request(seconds));
        assert_eq!(self.hash(), before, "the original changed");

        let output = report.outputs[0].clone();
        let info = SourceInfo::read(&self.tools, &output).unwrap();
        let slack = 0.25 * seconds.len() as f64;
        assert!(
            (info.duration - expected_seconds).abs() < slack,
            "lasts {} instead of {expected_seconds}",
            info.duration
        );
        for track in info.tracks.iter().filter(|t| t.kind == TrackKind::Audio) {
            let offset = (track.start.unwrap() - info.video.start.unwrap()).abs();
            assert!(offset < 0.1, "sound and picture start {offset} s apart");
        }
        let errors = self
            .tools
            .decode(&output, 0.0, 600.0, &self.cancel)
            .unwrap();
        let errors: Vec<_> = errors
            .lines()
            .filter(|line| !line.contains("dts to muxer"))
            .collect();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(
            self.files().len(),
            2,
            "temporaries left: {:?}",
            self.files()
        );
        assert_eq!(
            fs::metadata(&output).unwrap().modified().unwrap(),
            fs::metadata(&self.video).unwrap().modified().unwrap()
        );
        (output, info)
    }

    fn audio_tracks(info: &SourceInfo) -> usize {
        let is_audio = |track: &&probe::Track| track.kind == TrackKind::Audio;
        info.tracks.iter().filter(is_audio).count()
    }
}

/// Two pieces far from a keyframe: they start at 0 and 20 s.
const TWO: &[(f64, f64)] = &[(4.0, 6.0), (24.0, 28.0)];
const TWO_SECONDS: f64 = 6.0 + 8.0;

#[test]
fn two_pieces_of_h264_with_reordered_frames() {
    let Some(fixture) = Fixture::plain("match.mp4") else {
        return;
    };
    let (output, info) = fixture.check(TWO, TWO_SECONDS);
    assert_eq!(output.file_name().unwrap(), "match_cut.mp4");
    assert!(info.video.has_b_frames);
}

/// A tiny picture of a moment, to tell one from another.
fn picture(file: &Path, at: f64) -> Vec<u8> {
    let result = no_window_command(&find_binary("ffmpeg").unwrap())
        .args(["-v", "error", "-ss", &at.to_string(), "-i"])
        .arg(file)
        .args(["-frames:v", "1", "-vf", "scale=64:36,format=gray"])
        .args(["-f", "rawvideo", "-"])
        .output()
        .unwrap();
    assert_eq!(result.stdout.len(), 64 * 36, "no picture at {at}");
    result.stdout
}

fn difference(one: &[u8], other: &[u8]) -> f64 {
    let apart = |(a, b): (&u8, &u8)| f64::from(a.abs_diff(*b));
    one.iter().zip(other).map(apart).sum::<f64>() / one.len() as f64
}

/// Checks that each moment of the result is the one of the original.
fn shows(fixture: &Fixture, output: &Path, moments: &[(f64, f64)]) {
    for &(at, original) in moments {
        let shown = picture(output, at);
        let closest = (0..30)
            .map(|second| f64::from(second) + original.fract())
            .min_by(|a, b| {
                let away = |at: &f64| difference(&shown, &picture(&fixture.video, *at));
                away(a).total_cmp(&away(b))
            })
            .unwrap();
        assert_eq!(closest, original, "at {at} s");
    }
}

/// Clips chosen by the user: the last one first, and two that overlap.
#[test]
fn clips_are_joined_as_listed() {
    let Some(fixture) = Fixture::plain("match.mp4") else {
        return;
    };
    let clips = [(20.0, 25.0), (0.0, 6.0), (4.0, 8.0)];
    let mut request = fixture.request(&clips);
    let refused = fixture.cut_with(&request, &|_| {}).unwrap_err();
    assert_eq!(refused, CutError::InvalidRanges);

    request.any_order = true;
    let output = fixture.cut(&request).outputs[0].clone();
    // The third one starts at the keyframe before: 0 s.
    let info = SourceInfo::read(&fixture.tools, &output).unwrap();
    assert!((info.duration - 19.0).abs() < 0.75, "{}", info.duration);
    let sound = info.tracks.iter().find(|t| t.kind == TrackKind::Audio);
    let offset = sound.unwrap().start.unwrap() - info.video.start.unwrap();
    assert!(offset.abs() < 0.1, "{offset} s apart");
    shows(
        &fixture,
        &output,
        &[(2.5, 22.5), (7.5, 2.5), (13.5, 2.5), (17.5, 6.5)],
    );

    request.precision = exact(AudioMode::Aac);
    let output = fixture.cut(&request).outputs[0].clone();
    let info = SourceInfo::read(&fixture.tools, &output).unwrap();
    assert!((info.duration - 15.0).abs() < 0.3, "{}", info.duration);
    shows(&fixture, &output, &[(2.5, 22.5), (7.5, 2.5), (13.5, 6.5)]);
}

/// The sound of this one goes on after the picture.
#[test]
fn the_sound_can_be_left_out() {
    let sine = ["-f", "lavfi", "-i", "sine=duration=33", "-c:a", "aac"];
    let args = [&["-f", "lavfi", "-i", TESTSRC], &sine[..], H264].concat();
    let Some(fixture) = Fixture::new("match.mp4", &args) else {
        return;
    };
    for precision in [CutPrecision::Keyframe, exact(AudioMode::Aac)] {
        // One piece, several, the end and the whole video.
        for pieces in [&[(0.0, 10.0)][..], TWO, &[(20.0, 33.0)], &[(0.0, 33.0)]] {
            let mut request = fixture.request(pieces);
            request.precision = precision.clone();
            request.drop_audio = true;
            let report = fixture.cut(&request);
            assert_eq!(report.warnings, [], "{pieces:?}");
            let info = SourceInfo::read(&fixture.tools, &report.outputs[0]).unwrap();
            assert!(!info.has_audio(), "{pieces:?}");
            assert_eq!(info.tracks.len(), 1);
        }
    }
    // With its sound, there is nothing to do to the whole video.
    let request = fixture.request(&[(0.0, 33.0)]);
    let error = fixture.cut_with(&request, &|_| {}).unwrap_err();
    assert_eq!(error, CutError::NothingToCut);
}

/// Without this, the second one would go back to the keyframe before it.
#[test]
fn a_clip_that_goes_on_where_the_last_one_ended_repeats_nothing() {
    let Some(fixture) = Fixture::plain("match.mp4") else {
        return;
    };
    let mut request = fixture.request(&[(20.0, 24.0), (10.0, 14.0), (14.0, 17.0)]);
    request.any_order = true;
    let output = fixture.cut(&request).outputs[0].clone();
    let info = SourceInfo::read(&fixture.tools, &output).unwrap();
    assert!((info.duration - 11.0).abs() < 0.5, "{}", info.duration);
}

#[test]
fn clips_never_replace_the_original() {
    let Some(fixture) = Fixture::plain("match.mp4") else {
        return;
    };
    let before = fixture.hash();
    let mut request = fixture.request(&[(20.0, 25.0), (0.0, 6.0)]);
    request.any_order = true;
    request.destination = CutDestination::ReplaceOriginal { confirmed: true };
    let refused = fixture.cut_with(&request, &|_| {}).unwrap_err();
    assert!(matches!(refused, CutError::InvalidRequest(_)), "{refused}");
    assert_eq!(fixture.hash(), before);
    assert_eq!(fixture.files(), ["match.mp4"]);
}

/// The editor asks for a name. It is never taken from another file.
#[test]
fn the_name_of_the_first_piece_names_the_joined_result() {
    let Some(fixture) = Fixture::plain("match.mp4") else {
        return;
    };
    let mut request = fixture.request(TWO);
    request.keep[0].name = Some("final: home".into());
    let names = [(); 2].map(|()| fixture.cut(&request).outputs[0].clone());
    let names = names.map(|path| path.file_name().unwrap().to_string_lossy().into_owned());
    assert_eq!(names, ["final home.mp4", "final home (2).mp4"]);
}

#[test]
fn five_pieces() {
    let args: Vec<&str> = [
        &[
            "-f",
            "lavfi",
            "-i",
            TESTSRC,
            "-f",
            "lavfi",
            "-i",
            "sine=duration=30",
        ][..],
        &[
            "-c:v", "libx264", "-preset", "veryfast", "-bf", "2", "-g", "60",
        ],
        &[
            "-keyint_min",
            "60",
            "-sc_threshold",
            "0",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
        ],
    ]
    .concat();
    let Some(fixture) = Fixture::new("match.mp4", &args) else {
        return;
    };
    // Keyframes every 2 s: the pieces start at 0, 4, 10, 16 and 24.
    let pieces = [
        (0.5, 2.0),
        (5.0, 7.0),
        (10.0, 12.0),
        (17.5, 20.0),
        (24.1, 27.0),
    ];
    fixture.check(&pieces, 2.0 + 3.0 + 2.0 + 4.0 + 3.0);
}

/// x265 writes open groups of pictures: frames right after a keyframe need the
/// ones before it, which the cut removed.
#[test]
fn hevc_keeps_the_tag_apple_players_need() {
    let args: Vec<&str> = [
        &[
            "-f",
            "lavfi",
            "-i",
            TESTSRC,
            "-f",
            "lavfi",
            "-i",
            "sine=duration=30",
        ][..],
        &["-c:v", "libx265", "-preset", "ultrafast", "-x265-params"],
        &["log-level=error:keyint=300:min-keyint=300:scenecut=0"],
        &["-pix_fmt", "yuv420p", "-tag:v", "hvc1", "-c:a", "aac"],
    ]
    .concat();
    let Some(fixture) = Fixture::new("phone.mp4", &args) else {
        return;
    };
    let (output, info) = fixture.check(TWO, TWO_SECONDS);
    assert_eq!(info.video.codec, "hevc");
    let bytes = fs::read(output).unwrap();
    assert!(bytes.windows(4).any(|word| word == b"hvc1"));
}

#[test]
fn a_video_without_sound() {
    let args = [&["-f", "lavfi", "-i", TESTSRC][..], H264].concat();
    let Some(fixture) = Fixture::new("drone.mp4", &args) else {
        return;
    };
    let (_, info) = fixture.check(TWO, TWO_SECONDS);
    assert_eq!(Fixture::audio_tracks(&info), 0);
}

fn two_audios(name: &str) -> Option<Fixture> {
    let inputs = [
        "-f",
        "lavfi",
        "-i",
        TESTSRC,
        "-f",
        "lavfi",
        "-i",
        "sine=duration=30",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=880:duration=30",
        "-map",
        "0",
        "-map",
        "1",
        "-map",
        "2",
        "-c:a",
        "aac",
        "-metadata",
        "creation_time=2024-05-01T10:00:00Z",
        "-metadata:s:a:0",
        "language=spa",
        "-metadata:s:a:1",
        "language=eng",
    ];
    Fixture::new(name, &[&inputs[..], H264].concat())
}

#[test]
fn both_audio_tracks_and_the_metadata_survive() {
    let Some(fixture) = two_audios("talk.mp4") else {
        return;
    };
    let (output, info) = fixture.check(TWO, TWO_SECONDS);
    assert_eq!(Fixture::audio_tracks(&info), 2);
    assert!(info.media.captured_at.unwrap().starts_with("2024-05-01"));
    let args = ["-show_entries", "stream_tags=language", "-of", "csv=p=0"].map(String::from);
    let languages = fixture.tools.ffprobe(&args, &output).unwrap();
    assert!(
        languages.contains("spa") && languages.contains("eng"),
        "{languages}"
    );
}

#[test]
fn a_rotated_video_stays_rotated() {
    let Some(fixture) = Fixture::plain("flat.mp4") else {
        return;
    };
    let fixture = fixture.derive("phone.mov", &["-display_rotation", "90"], &[]);
    let source = SourceInfo::read(&fixture.tools, &fixture.video).unwrap();
    assert_eq!(source.media.rotation, 270);
    for pieces in [TWO, &[(12.0, 15.0)][..]] {
        let seconds = if pieces.len() == 2 { TWO_SECONDS } else { 5.0 };
        let (output, info) = fixture.check(pieces, seconds);
        assert_eq!(info.media.rotation, 270);
        assert_eq!(output.extension().unwrap(), "mov");
        fs::remove_file(output).unwrap();
    }
}

#[test]
fn matroska_stays_matroska() {
    let Some(fixture) = two_audios("a.mp4") else {
        return;
    };
    let fixture = fixture.derive("talk.mkv", &[], &[]);
    let (output, info) = fixture.check(TWO, TWO_SECONDS);
    assert_eq!(output.extension().unwrap(), "mkv");
    assert_eq!(Fixture::audio_tracks(&info), 2);
}

#[test]
fn camera_streams_become_mp4() {
    let Some(fixture) = two_audios("a.mp4") else {
        return;
    };
    let fixture = fixture.derive("00001.mts", &[], &[]);
    for (pieces, seconds) in [(TWO, TWO_SECONDS), (&[(14.0, 25.0)][..], 15.0)] {
        let (output, info) = fixture.check(pieces, seconds);
        assert_eq!(output.extension().unwrap(), "mp4");
        assert_eq!(Fixture::audio_tracks(&info), 2);
        fs::remove_file(output).unwrap();
    }
}

#[test]
fn old_formats_end_in_a_container_that_can_hold_them() {
    let sine = ["-f", "lavfi", "-i", "sine=duration=30"];
    let cases: [(&str, &[&str], &str); 4] = [
        (
            "a.mpg",
            &["-c:v", "mpeg2video", "-g", "15", "-bf", "2", "-c:a", "mp2"],
            "mkv",
        ),
        (
            "b.webm",
            &[
                "-c:v",
                "libvpx",
                "-deadline",
                "realtime",
                "-g",
                "150",
                "-c:a",
                "libopus",
            ],
            "webm",
        ),
        (
            "c.avi",
            &["-c:v", "mjpeg", "-pix_fmt", "yuvj420p", "-c:a", "pcm_s16le"],
            "avi",
        ),
        (
            "d.avi",
            &["-c:v", "mpeg4", "-bf", "2", "-g", "60", "-c:a", "mp3"],
            "mp4",
        ),
    ];
    std::thread::scope(|scope| {
        for (name, codecs, extension) in cases {
            scope.spawn(move || {
                let args = [&["-f", "lavfi", "-i", TESTSRC][..], &sine, codecs].concat();
                let Some(fixture) = Fixture::new(name, &args) else {
                    return;
                };
                let request = fixture.request(&[(5.0, 8.0), (20.0, 24.0)]);
                let report = fixture
                    .cut_with(&request, &|_| {})
                    .unwrap_or_else(|error| panic!("{name}: {error}"));
                assert_eq!(report.outputs[0].extension().unwrap(), extension, "{name}");
            });
        }
    });
}

#[test]
fn subtitles_travel_and_do_not_delay_the_picture() {
    let Some(fixture) = Fixture::plain("a.mp4") else {
        return;
    };
    let subtitles = fixture.dir.path().join("s.srt");
    // The first one covers the keyframe at 20 s.
    fs::write(
        &subtitles,
        "1\n00:00:12,000 --> 00:00:21,000\nlong\n\n2\n00:00:23,000 --> 00:00:25,000\nlate\n",
    )
    .unwrap();
    let path = subtitles.to_string_lossy().into_owned();
    let fixture = fixture.derive(
        "talk.mp4",
        &["-i", &path],
        &[
            "-map", "1", "-map", "-0", "-map", "1:v", "-map", "1:a", "-map", "0:s", "-c:s",
            "mov_text",
        ],
    );
    fs::remove_file(&subtitles).unwrap();
    let ends_mid_subtitle = &[(10.0, 15.0)][..];
    for (pieces, seconds) in [
        (TWO, TWO_SECONDS),
        (&[(22.0, 28.0)][..], 8.0),
        (ends_mid_subtitle, 5.0),
    ] {
        let (output, info) = fixture.check(pieces, seconds);
        assert!(info
            .tracks
            .iter()
            .any(|track| track.kind == TrackKind::Subtitle));
        fs::remove_file(output).unwrap();

        let mut request = fixture.request(pieces);
        request.precision = exact(AudioMode::Aac);
        fs::remove_file(&fixture.cut(&request).outputs[0]).unwrap();
    }
}

#[test]
fn separate_clips_get_their_own_names() {
    let Some(fixture) = Fixture::plain("match.mp4") else {
        return;
    };
    let mut request = fixture.request(&[(0.0, 4.0), (10.0, 13.0), (21.0, 24.0)]);
    request.output = CutOutput::Separate;
    request.keep[1].name = Some("goal: 1/0".into());
    let folder = fixture.dir.path().join("clips");
    request.destination = CutDestination::Folder {
        path: folder.to_string_lossy().into_owned(),
    };

    let report = fixture.cut(&request);

    let lengths: Vec<f64> = report
        .outputs
        .iter()
        .map(|output| SourceInfo::read(&fixture.tools, output).unwrap().duration)
        .collect();
    for (length, expected) in lengths.iter().zip([4.0, 3.0, 4.0]) {
        assert!((length - expected).abs() < 0.25, "{lengths:?}");
    }
    assert_eq!(report.outputs[0].file_name().unwrap(), "match_01.mp4");
    assert_eq!(report.outputs[2].file_name().unwrap(), "match_03.mp4");
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 3);
}

fn exact(audio: AudioMode) -> CutPrecision {
    CutPrecision::Exact {
        video: Box::new(VideoSettings {
            codec: VideoCodec::H264,
            speed_preset: "ultrafast".into(),
            audio,
            hardware_acceleration: HardwareAcceleration::Software,
            ..VideoSettings::default()
        }),
    }
}

#[test]
fn an_exact_cut_starts_where_it_was_asked() {
    let Some(fixture) = two_audios("match.mp4") else {
        return;
    };
    for (audio, tracks) in [
        (AudioMode::Aac, 2),
        (AudioMode::Copy, 2),
        (AudioMode::Drop, 0),
    ] {
        for (pieces, expected) in [(TWO, 6.0), (&[(14.0, 25.0)][..], 11.0)] {
            let mut request = fixture.request(pieces);
            request.precision = exact(audio);
            let output = &fixture.cut(&request).outputs[0];
            let info = SourceInfo::read(&fixture.tools, output).unwrap();
            assert!(
                (info.duration - expected).abs() < 0.2,
                "{audio:?} lasts {}",
                info.duration
            );
            assert_eq!(Fixture::audio_tracks(&info), tracks);
            fs::remove_file(output).unwrap();
        }
    }
}

/// Whatever this computer has: every graphics card that works must also
/// produce pieces that can be joined.
#[test]
fn an_exact_cut_works_on_every_available_encoder() {
    let Some(fixture) = Fixture::plain("match.mp4") else {
        return;
    };
    let backends = fixture
        .tools
        .detect_capabilities()
        .capabilities
        .video_backends;
    for backend in backends.iter().filter(|backend| backend.available) {
        for &codec in &backend.codecs {
            let mut request = fixture.request(TWO);
            request.precision = CutPrecision::Exact {
                video: Box::new(VideoSettings {
                    codec,
                    ..VideoSettings::default()
                }),
            };
            let report = prepare(
                &request,
                &CutContext {
                    tools: &fixture.tools,
                    video_backends: &|| Ok(vec![backend.clone()]),
                    backup_dir: fixture.dir.path(),
                    temp_tag: "",
                    cancel: &fixture.cancel,
                    on_progress: &|_| {},
                },
            )
            .and_then(PreparedCut::publish)
            .unwrap_or_else(|error| panic!("{:?} {codec:?}: {error}", backend.backend));
            let info = SourceInfo::read(&fixture.tools, &report.outputs[0]).unwrap();
            assert!((info.duration - 6.0).abs() < 0.2, "{}", info.duration);
            println!("{:?} {codec:?} works", backend.backend);
            fs::remove_file(&report.outputs[0]).unwrap();
        }
    }
}

/// Copying sound that MP4 cannot hold makes the batch settings fall back to
/// AAC.
#[test]
fn an_exact_cut_uses_the_audio_fallback() {
    let args = [
        &[
            "-f",
            "lavfi",
            "-i",
            TESTSRC,
            "-f",
            "lavfi",
            "-i",
            "sine=duration=30",
        ][..],
        H264,
        &["-c:a", "wmav2"],
    ]
    .concat();
    let Some(fixture) = Fixture::new("old.avi", &args) else {
        return;
    };
    let mut request = fixture.request(&[(14.0, 20.0)]);
    request.precision = exact(AudioMode::Copy);
    let info = SourceInfo::read(&fixture.tools, &fixture.cut(&request).outputs[0]).unwrap();
    assert_eq!(info.media.audio_codec.as_deref(), Some("aac"));
}

#[test]
fn a_gap_without_a_keyframe_is_never_played_twice() {
    let Some(fixture) = Fixture::plain("match.mp4") else {
        return;
    };
    let report = fixture.cut(&fixture.request(&[(0.0, 4.0), (6.0, 15.0)]));
    let info = SourceInfo::read(&fixture.tools, &report.outputs[0]).unwrap();
    assert!((info.duration - 15.0).abs() < 0.25, "{}", info.duration);
    assert_eq!(report.warnings, [CutWarning::GapKept]);

    let error = fixture
        .cut_with(&fixture.request(&[(6.0, 30.0)]), &|_| {})
        .unwrap_err();
    assert!(matches!(error, CutError::Unreliable(_)), "{error}");
}

#[test]
fn replacing_keeps_the_original_file_in_the_backup_folder() {
    let Some(fixture) = Fixture::plain("match.mp4") else {
        return;
    };
    let before = fixture.hash();
    let mut request = fixture.request(TWO);
    request.destination = CutDestination::ReplaceOriginal { confirmed: false };
    assert!(matches!(
        fixture.cut_with(&request, &|_| {}).unwrap_err(),
        CutError::InvalidRequest(_)
    ));
    assert_eq!(fixture.hash(), before);

    request.destination = CutDestination::ReplaceOriginal { confirmed: true };
    let report = fixture.cut(&request);

    assert_eq!(report.outputs, std::slice::from_ref(&fixture.video));
    assert_ne!(fixture.hash(), before);
    fs::rename(report.backup.unwrap(), &fixture.video).unwrap();
    assert_eq!(fixture.hash(), before);
}

/// Cancels at several moments: splitting, joining and right before the end.
#[test]
fn cancelling_leaves_no_trace() {
    let Some(fixture) = Fixture::plain("match.mp4") else {
        return;
    };
    let before = fixture.hash();
    for precision in [CutPrecision::Keyframe, exact(AudioMode::Aac)] {
        for moment in [0.0, 0.3, 0.6, 0.94] {
            fixture.cancel.store(false, Ordering::Relaxed);
            let mut request = fixture.request(TWO);
            request.precision = precision.clone();
            let error = fixture
                .cut_with(&request, &|progress| {
                    if progress >= moment {
                        fixture.cancel.store(true, Ordering::Relaxed);
                    }
                })
                .unwrap_err();
            assert_eq!(error, CutError::Cancelled, "at {moment}");
            assert_eq!(fixture.files(), ["match.mp4"]);
            assert_eq!(fixture.hash(), before);
        }
    }
}

#[test]
fn a_damaged_video_is_refused_without_a_trace() {
    let Some(fixture) = Fixture::plain("match.mp4") else {
        return;
    };
    // Rubbish over the pictures around 20 s, where the second piece starts.
    let mut bytes = fs::read(&fixture.video).unwrap();
    let (from, to) = (bytes.len() / 4, bytes.len() * 9 / 10);
    for (index, byte) in bytes[from..to].iter_mut().enumerate() {
        *byte = (index * 31 % 251) as u8;
    }
    fs::write(&fixture.video, &bytes).unwrap();
    let before = fixture.hash();

    let error = fixture
        .cut_with(&fixture.request(TWO), &|_| {})
        .unwrap_err();

    assert!(matches!(error, CutError::Unreliable(_)), "{error:?}");
    assert_eq!(fixture.files(), ["match.mp4"]);
    assert_eq!(fixture.hash(), before);
}

#[test]
fn progress_only_moves_forward() {
    let Some(fixture) = Fixture::plain("match.mp4") else {
        return;
    };
    let seen = Mutex::new(vec![0.0f32]);
    fixture
        .cut_with(&fixture.request(TWO), &|progress| {
            seen.lock().unwrap().push(progress)
        })
        .unwrap();
    let seen = seen.into_inner().unwrap();
    assert!(seen.windows(2).all(|pair| pair[0] <= pair[1]), "{seen:?}");
    assert_eq!(seen.last(), Some(&1.0));
}

#[test]
fn keyframes_are_found_around_a_point_in_any_container() {
    let Some(mut fixture) = Fixture::plain("a.mp4") else {
        return;
    };
    for name in ["b.mkv", "c.mts", "d.mp4"] {
        fixture = fixture.derive(name, &[], &[]);
        for (at_ms, expected) in [(0, 0), (9_900, 0), (14_000, 10_000), (29_000, 20_000)] {
            let found = keyframe_before(&fixture.video, at_ms).unwrap();
            assert!(found.abs_diff(expected) <= 40, "{name}: {found} at {at_ms}");
            assert_eq!(
                keyframe_before(&fixture.video, found).unwrap(),
                found,
                "{name}"
            );
        }
    }
    assert_eq!(probe_media(&fixture.video).unwrap().duration_ms / 100, 300);
}

/// They leave out when some frames are shown, and which ones changes with the
/// content.
#[test]
fn keyframes_of_old_formats_are_where_they_are_seen() {
    let codecs = ["-c:v", "mpeg2video", "-g", "15", "-bf", "2"];
    let args = [&["-f", "lavfi", "-i", TESTSRC], &codecs[..]].concat();
    let Some(fixture) = Fixture::new("a.mpg", &args) else {
        return;
    };
    for second in 1..29 {
        let found = keyframe_before(&fixture.video, second * 1000 + 250).unwrap();
        assert!(found.abs_diff(second * 1000) <= 20, "{found} at {second} s");
    }
}

/// The usual trim is one piece, which takes another path than joining.
#[test]
fn one_piece_keeps_the_capture_date_and_the_phone_tags() {
    let Some(mut fixture) = two_audios("a.mp4") else {
        return;
    };
    for name in ["b.mov", "c.mkv", "d.mp4"] {
        fixture = fixture.derive(
            name,
            &[],
            &[
                "-map_metadata",
                "0",
                "-movflags",
                "+use_metadata_tags",
                "-metadata",
                "creation_time=2024-05-01T10:00:00Z",
                "-metadata",
                "com.android.version=14",
                "-metadata",
                "location=+40.0000-003.0000/",
            ],
        );
        let (output, info) = fixture.check(&[(14.0, 25.0)], 15.0);
        // Some versions of ffmpeg write the fraction and others do not.
        let captured_at = info.media.captured_at.unwrap_or_default();
        assert_eq!(
            captured_at.replace(".000000Z", "Z"),
            "2024-05-01T10:00:00Z",
            "{name}"
        );
        let args = ["-show_entries", "format_tags:stream_tags=language"].map(String::from);
        let tags = fixture
            .tools
            .ffprobe(&args, &output)
            .unwrap()
            .to_lowercase();
        for wanted in ["com.android.version=14", "+40.0", "language=spa"] {
            assert!(tags.contains(wanted), "{name} lost {wanted}: {tags}");
        }
        fs::remove_file(output).unwrap();
    }
}

#[test]
fn pieces_are_joined_in_folders_with_any_name() {
    let Some(fixture) = Fixture::plain("match.mp4") else {
        return;
    };
    for name in ["a#b", "l'été d'or", "100%20 %03d", "ñandú"] {
        let folder = fixture.dir.path().join(name);
        fs::create_dir(&folder).unwrap();
        let video = folder.join("match.mp4");
        fs::copy(&fixture.video, &video).unwrap();
        let mut request = fixture.request(TWO);
        request.source = video.to_string_lossy().into_owned();
        let report = fixture
            .cut_with(&request, &|_| {})
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        let info = SourceInfo::read(&fixture.tools, &report.outputs[0]).unwrap();
        assert!((info.duration - TWO_SECONDS).abs() < 0.5, "{name}");
    }
}

/// As long as it should be, thanks to the sound alone.
#[test]
fn a_picture_that_ends_early_is_noticed() {
    let Some(fixture) = Fixture::plain("match.mp4") else {
        return;
    };
    let source = SourceInfo::read(&fixture.tools, &fixture.video).unwrap();
    let path = fixture.video.to_string_lossy().into_owned();
    for name in ["short.mp4", "short.mkv"] {
        let broken = fixture.dir.path().join(name);
        let args = [
            "-t", "3", "-i", &path, "-i", &path, "-map", "0:v", "-map", "1:a", "-c", "copy",
        ];
        ffmpeg(&args, &broken);
        let error = expected(&source, &[(0.0, 30.0)])
            .check_structure(&fixture.tools, &broken)
            .unwrap_err();
        assert!(matches!(error, CutError::Unreliable(_)), "{name}");
    }
    expected(&source, &[(0.0, 30.0)])
        .check_structure(&fixture.tools, &fixture.video)
        .unwrap();
}

/// Other programs trim by hiding the frames before the marker, which stay in
/// the file. They must not come back.
#[test]
fn a_video_that_was_already_trimmed_can_be_cut() {
    let Some(fixture) = Fixture::plain("a.mp4") else {
        return;
    };
    // Keyframes at 10 and 20 s: the first 4 s are hidden and 16 are seen.
    let fixture = fixture.derive("phone.mov", &["-ss", "14"], &[]);
    let source = SourceInfo::read(&fixture.tools, &fixture.video).unwrap();
    assert!((source.duration - 16.0).abs() < 0.2, "{}", source.duration);

    for (pieces, seconds) in [
        (&[(0.0, 5.0)][..], 5.0),
        (&[(3.0, 12.0)], 12.0),
        (&[(8.0, 12.0)], 6.0),
        (&[(0.0, 3.0), (8.0, 12.0)], 9.0),
    ] {
        let (output, _) = fixture.check(pieces, seconds);
        // Same first picture as the source shows.
        let first = |path: &Path| {
            let result = no_window_command(&find_binary("ffmpeg").unwrap())
                .args(["-v", "error", "-i"])
                .arg(path)
                .args(["-map", "0:v", "-frames:v", "1", "-f", "framemd5", "-"])
                .output()
                .unwrap();
            let text = String::from_utf8_lossy(&result.stdout).into_owned();
            let line = text.lines().last().unwrap();
            line.rsplit(',').next().unwrap().trim().to_string()
        };
        assert_eq!(
            first(&output) == first(&fixture.video),
            pieces[0].0 < 6.0,
            "{pieces:?}"
        );
        fs::remove_file(output).unwrap();
    }
}

#[test]
fn a_piece_after_the_sound_ends_is_accepted() {
    let args = [
        &["-f", "lavfi", "-i", TESTSRC][..],
        &["-f", "lavfi", "-i", "sine=duration=8", "-c:a", "aac"],
        H264,
    ]
    .concat();
    let Some(mut fixture) = Fixture::new("a.mp4", &args) else {
        return;
    };
    for name in ["b.mov", "c.mts", "d.mkv", "e.mp4"] {
        fixture = fixture.derive(name, &[], &[]);
        for (pieces, seconds) in [
            (&[(21.0, 26.0)][..], 6.0),
            (&[(0.0, 4.0), (21.0, 26.0)], 10.0),
        ] {
            let report = fixture
                .cut_with(&fixture.request(pieces), &|_| {})
                .unwrap_or_else(|error| panic!("{name} {pieces:?}: {error}"));
            let output = &report.outputs[0];
            let info = SourceInfo::read(&fixture.tools, output).unwrap();
            let slack = 0.25 * pieces.len() as f64;
            assert!((info.duration - seconds).abs() < slack, "{name}");
            fs::remove_file(output).unwrap();
        }
    }
}

/// Lengths of the exact and the fast cut of `pieces`.
fn both_ways(fixture: &Fixture, pieces: &[(f64, f64)]) -> [Result<f64, String>; 2] {
    [exact(AudioMode::Aac), CutPrecision::Keyframe].map(|precision| {
        let mut request = fixture.request(pieces);
        request.precision = precision;
        let report = fixture
            .cut_with(&request, &|_| {})
            .map_err(|error| error.to_string())?;
        let info = SourceInfo::read(&fixture.tools, &report.outputs[0])?;
        fs::remove_file(&report.outputs[0]).map_err(|error| error.to_string())?;
        Ok(info.duration)
    })
}

fn assert_length(what: &str, length: &Result<f64, String>, expected: f64, pieces: usize) {
    let slack = 0.25 * pieces as f64;
    match length {
        Ok(length) if (length - expected).abs() < slack => {}
        other => panic!("{what}: {other:?} instead of {expected}"),
    }
}

#[test]
fn very_short_pieces_are_kept() {
    let Some(fixture) = Fixture::plain("match.mp4") else {
        return;
    };
    // The second one is short after moving to its keyframe too.
    for (pieces, exact_length, fast_length) in [
        (&[(10.0, 10.15)][..], 0.15, 0.15),
        (&[(4.0, 4.2), (10.0, 14.0)], 4.2, 8.2),
        (&[(10.0, 10.1), (20.0, 24.0)], 4.1, 4.1),
    ] {
        let [exact, fast] = both_ways(&fixture, pieces);
        assert_length(
            &format!("exact {pieces:?}"),
            &exact,
            exact_length,
            pieces.len(),
        );
        assert_length(
            &format!("fast {pieces:?}"),
            &fast,
            fast_length,
            pieces.len(),
        );
    }
}

#[test]
fn sound_that_starts_late_is_not_an_error() {
    let args = [
        &["-f", "lavfi", "-i", TESTSRC][..],
        &["-itsoffset", "8", "-f", "lavfi", "-i", "sine=duration=22"],
        &["-c:a", "aac"],
        H264,
    ]
    .concat();
    let Some(mut fixture) = Fixture::new("a.mp4", &args) else {
        return;
    };
    let mut wrong = Vec::new();
    for name in ["b.mkv", "c.mp4"] {
        fixture = fixture.derive(name, &[], &[]);
        for (pieces, exact_length, fast_length) in [
            (&[(0.0, 5.0)][..], 5.0, 5.0),
            (&[(4.0, 12.0)], 8.0, 12.0),
            (&[(0.0, 5.0), (20.0, 25.0)], 10.0, 10.0),
            (&[(4.0, 9.0), (20.0, 25.0)], 10.0, 14.0),
        ] {
            let [exact, fast] = both_ways(&fixture, pieces);
            for (way, length, expected) in
                [("exact", exact, exact_length), ("fast", fast, fast_length)]
            {
                let slack = 0.25 * pieces.len() as f64;
                if !matches!(length, Ok(length) if (length - expected).abs() < slack) {
                    wrong.push(format!("{name} {way} {pieces:?}: {length:?}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The first 4 s and what comes after 13 s are in the file but hidden.
#[test]
fn an_exact_cut_of_an_already_trimmed_video_is_in_sync() {
    let Some(fixture) = Fixture::plain("a.mp4") else {
        return;
    };
    let mut wrong = Vec::new();
    let mut fixture = fixture.derive("phone.mov", &["-ss", "14"], &[]);
    for name in ["phone.mov", "both.mov"] {
        if name == "both.mov" {
            hide_after(&mut fixture, name, 13.0);
        }
        for (pieces, fast_length) in [
            (&[(6.5, 8.0)][..], 2.0),
            (&[(0.0, 2.0)], 2.0),
            (&[(0.0, 3.0), (6.5, 8.0)], 5.0),
            (&[(0.0, 3.0), (8.0, 13.0)], 10.0),
        ] {
            let [exact, fast] = both_ways(&fixture, pieces);
            let exact_length = pieces.iter().map(|(start, end)| end - start).sum();
            for (way, length, expected) in
                [("exact", exact, exact_length), ("fast", fast, fast_length)]
            {
                let slack = 0.25 * pieces.len() as f64;
                if !matches!(length, Ok(length) if (length - expected).abs() < slack) {
                    wrong.push(format!("{name} {way} {pieces:?}: {length:?}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Hidden frames only at the end, up to the next keyframe.
#[test]
fn what_is_hidden_after_the_end_stays_hidden() {
    let Some(mut fixture) = Fixture::plain("a.mp4") else {
        return;
    };
    hide_after(&mut fixture, "phone.mp4", 13.0);
    for (pieces, seconds) in [
        (&[(10.0, 13.0)][..], 3.0),
        (&[(0.0, 3.0), (10.0, 13.0)], 6.0),
    ] {
        for length in both_ways(&fixture, pieces) {
            assert_length(&format!("{pieces:?}"), &length, seconds, pieces.len());
        }
    }
}

/// Shortens what the edit lists of the video show, leaving the frames there.
fn hide_after(fixture: &mut Fixture, name: &str, seconds: f64) {
    let mut bytes = fs::read(&fixture.video).unwrap();
    let find = |bytes: &[u8], from: usize, name: &[u8]| {
        let found = bytes[from..].windows(4).position(|word| word == name);
        found.map(|at| from + at)
    };
    let number = |bytes: &[u8], at: usize| {
        u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize
    };
    let header = find(&bytes, 0, b"mvhd").unwrap();
    // Version 0: flags, two dates, time scale.
    let scale = number(&bytes, header + 16) as f64;
    let mut at = 0;
    while let Some(list) = find(&bytes, at, b"elst") {
        assert_eq!(number(&bytes, list + 8), 1, "one edit");
        let shown = ((seconds * scale) as u32).to_be_bytes();
        bytes[list + 12..list + 16].copy_from_slice(&shown);
        at = list + 4;
    }
    assert!(at > 0, "no edit list");
    fs::remove_file(&fixture.video).unwrap();
    fixture.video = fixture.dir.path().join(name);
    fs::write(&fixture.video, bytes).unwrap();
    let source = SourceInfo::read(&fixture.tools, &fixture.video).unwrap();
    assert!((source.video.end.unwrap() - seconds).abs() < 0.2);
}

/// As long as the system allows, also when the extension grows.
#[test]
fn a_very_long_name_does_not_prevent_replacing() {
    let Some(fixture) = Fixture::plain("a.mp4") else {
        return;
    };
    let mut fixture = fixture;
    for (letters, extension) in [(222, "mp4"), (251, "mp4"), (252, "ts")] {
        fixture = fixture.derive(&format!("{}.{extension}", "n".repeat(letters)), &[], &[]);
        let before = fixture.hash();
        let mut request = fixture.request(&[(10.0, 15.0)]);
        request.destination = CutDestination::ReplaceOriginal { confirmed: true };
        let report = fixture
            .cut_with(&request, &|_| {})
            .unwrap_or_else(|error| panic!("{letters}: {error}"));
        let (backup, note) = (report.backup.unwrap(), report.note.unwrap());
        let folder = backup.parent().unwrap();
        let stage = TrimNote::read(&note).unwrap().stage_on_disk(folder);
        assert_eq!(stage, TrimStage::Replaced);
        assert!(note
            .to_string_lossy()
            .starts_with(&*backup.to_string_lossy()));
        fs::remove_file(&report.outputs[0]).unwrap();
        fs::rename(backup, &fixture.video).unwrap();
        assert_eq!(fixture.hash(), before);
    }
}

#[cfg(windows)]
#[test]
fn the_creation_date_of_the_file_survives() {
    use std::os::windows::fs::FileTimesExt;
    let Some(fixture) = Fixture::plain("match.mp4") else {
        return;
    };
    let created = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
    fs::File::options()
        .write(true)
        .open(&fixture.video)
        .unwrap()
        .set_times(fs::FileTimes::new().set_created(created))
        .unwrap();
    let output = &fixture.cut(&fixture.request(TWO)).outputs[0];
    assert_eq!(fs::metadata(output).unwrap().created().unwrap(), created);
}

/// Removes three parts of a long video and compares the time with copying the
/// result, three times. Both sides read from the disk and wait until
/// everything is written: a copy between caches says nothing about the disk.
/// The copy straight from the cache is printed too. Run it alone:
/// `QMO_LONG_VIDEO=<file> cargo test measure_long -- --ignored --nocapture`
#[test]
#[ignore = "needs a video of two hours in QMO_LONG_VIDEO"]
fn measure_long_cut() {
    use std::time::{Duration, Instant};

    /// Windows discards what it has cached of a file opened like this.
    fn forget_cached(path: &Path) {
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            const FILE_FLAG_NO_BUFFERING: u32 = 0x2000_0000;
            fs::OpenOptions::new()
                .read(true)
                .custom_flags(FILE_FLAG_NO_BUFFERING)
                .open(path)
                .unwrap();
        }
        #[cfg(not(windows))]
        let _ = path;
    }
    fn flush(path: &Path) {
        let file = fs::OpenOptions::new().write(true).open(path).unwrap();
        file.sync_all().unwrap();
    }

    let source = PathBuf::from(std::env::var_os("QMO_LONG_VIDEO").expect("QMO_LONG_VIDEO"));
    let tools = FfmpegTools::locate().unwrap();
    let minutes = |start: u64, end: u64| KeepRange {
        start_ms: start * 60_000 + 3_000,
        end_ms: end * 60_000,
        name: None,
    };
    let mut ratios = Vec::new();
    for _ in 0..3 {
        let folder = tempfile::tempdir_in(source.parent().unwrap()).unwrap();
        // A match without the warm-up, half-time and what comes after.
        let request = CutRequest {
            source: source.to_string_lossy().into_owned(),
            keep: vec![minutes(10, 55), minutes(70, 112)],
            any_order: false,
            drop_audio: false,
            output: CutOutput::Joined,
            precision: CutPrecision::Keyframe,
            destination: CutDestination::Folder {
                path: folder.path().to_string_lossy().into_owned(),
            },
        };
        forget_cached(&source);
        let started = Instant::now();
        let report = prepare(
            &request,
            &CutContext {
                tools: &tools,
                video_backends: &|| Ok(Vec::new()),
                backup_dir: folder.path(),
                temp_tag: "",
                cancel: &AtomicBool::new(false),
                on_progress: &|_| {},
            },
        )
        .and_then(PreparedCut::publish)
        .unwrap();
        let answered = started.elapsed();
        let result = &report.outputs[0];
        flush(result);
        let cut = started.elapsed();

        let copy = |cold: bool| -> Duration {
            let target = folder.path().join("copy.bin");
            if cold {
                forget_cached(result);
            }
            let started = Instant::now();
            fs::copy(result, &target).unwrap();
            if cold {
                flush(&target);
            }
            let elapsed = started.elapsed();
            fs::remove_file(target).unwrap();
            elapsed
        };
        let (cached, on_disk) = (copy(false), copy(true));
        let ratio = cut.as_secs_f64() / on_disk.as_secs_f64();
        println!(
            "source {} MB, result {} MB: cut {cut:.1?} (answers in {answered:.1?}), \
             copy {on_disk:.1?}, ratio {ratio:.2}; copy from cache {cached:.1?}",
            fs::metadata(&source).unwrap().len() / 1_000_000,
            fs::metadata(result).unwrap().len() / 1_000_000,
        );
        ratios.push(ratio);
    }
    ratios.sort_by(f64::total_cmp);
    println!("median ratio {:.2}", ratios[1]);
}

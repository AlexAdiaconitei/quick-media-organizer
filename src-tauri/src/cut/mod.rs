//! Cuts videos: removes parts of one, or takes pieces out of it.
//!
//! [`prepare`] does all the slow work next to the destination, in hidden
//! temporary files, and only hands over a [`PreparedCut`] that has passed its
//! checks. [`PreparedCut::publish`] then gives the files their names, which is
//! instant. Whatever happens before that, or if the cut is just dropped, the
//! temporaries disappear and the original has not been touched.

mod args;
mod container;
#[cfg(test)]
mod ffmpeg_tests;
mod files;
mod names;
mod note;
mod probe;
mod publish;
mod ranges;
mod space;
mod verify;

pub use files::{move_to_free_name, names_beside, set_aside, Fingerprint, Publication};
pub use names::{check_names, valid_stem, ChosenName};
pub use note::{TrimNote, TrimStage};
pub use publish::PreparedCut;
pub use space::available as available_space;

use crate::batch::video_backend::{next_attempt_index, resolve_video_encoding, VideoEncodeAttempt};
use crate::batch::{AudioMode, VideoBackendCapability, VideoCodec, VideoSettings};
use crate::fs_util::{is_open_elsewhere, while_held};
use crate::video::{EncodeRequest, FfmpegTools, CANCELLED};
use args::{
    apple_hevc_tag, copy_span, encode_span, is_mov_family, join, wants_faststart, Arguments, Span,
    Target,
};
use container::{select_tracks, Container, TrackSelection};
use probe::{to_ms, SourceInfo, Track, TrackKind};
use publish::Workspace;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use verify::{check_playback, Expected};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeepRange {
    pub start_ms: u64,
    pub end_ms: u64,
    /// Of the file with this piece. A joined one takes that of the first.
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CutOutput {
    Joined,
    Separate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum CutPrecision {
    /// Copies the streams. Pieces start at the keyframe before.
    Keyframe,
    /// Re-encodes, so pieces start where asked.
    Exact { video: Box<VideoSettings> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum CutDestination {
    /// Next to the original, under a free name.
    Sibling,
    Folder {
        path: String,
    },
    /// Only with [`CutOutput::Joined`].
    ReplaceOriginal {
        #[serde(default)]
        confirmed: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CutRequest {
    pub source: String,
    /// What stays, in order and without overlaps unless `any_order`.
    pub keep: Vec<KeepRange>,
    /// The pieces are clips: they go as listed, may overlap, and never replace
    /// the original.
    #[serde(default)]
    pub any_order: bool,
    /// Every audio track stays behind. Then the whole video can be asked for
    /// too: something is removed all the same.
    #[serde(default)]
    pub drop_audio: bool,
    pub output: CutOutput,
    pub precision: CutPrecision,
    pub destination: CutDestination,
}

impl CutRequest {
    /// What can be told without looking at the video.
    pub fn check(&self) -> Result<(), CutError> {
        if self.keep.is_empty() {
            return Err(CutError::InvalidRanges);
        }
        if let CutDestination::ReplaceOriginal { confirmed } = self.destination {
            if self.any_order {
                return Err(CutError::InvalidRequest(
                    "Clips never replace the original.",
                ));
            }
            if self.output != CutOutput::Joined {
                return Err(CutError::InvalidRequest(
                    "Only a single result can replace the original.",
                ));
            }
            if !confirmed {
                return Err(CutError::InvalidRequest(
                    "Replacing the original was not confirmed.",
                ));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MediaProbe {
    pub duration_ms: u64,
    /// As stored: `rotation` still has to be applied.
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub video_codec: String,
    pub audio_codec: Option<String>,
    /// Bits per second of all the audio tracks. Unknown in some containers.
    pub audio_bit_rate: Option<u64>,
    /// Clockwise degrees: 0, 90, 180 or 270.
    pub rotation: i32,
    pub size_bytes: u64,
    pub captured_at: Option<String>,
}

pub fn probe_media(path: &Path) -> Result<MediaProbe, String> {
    Ok(SourceInfo::read(&FfmpegTools::locate()?, path)?.media)
}

/// Where a piece that should start at `at_ms` starts without re-encoding.
pub fn keyframe_before(path: &Path, at_ms: u64) -> Result<u64, String> {
    let tools = FfmpegTools::locate()?;
    let source = SourceInfo::read(&tools, path)?;
    let keyframe = source.keyframe_before(&tools, path, at_ms as f64 / 1000.0)?;
    Ok(to_ms(keyframe))
}

#[derive(Debug, Clone, PartialEq)]
pub enum CutError {
    /// Empty, or out of order or overlapping when that was not asked for.
    InvalidRanges,
    /// The request contradicts itself, e.g. replacing a file with several.
    InvalidRequest(&'static str),
    TooShort,
    /// The whole video would stay.
    NothingToCut,
    NoSpace {
        needed: u64,
        available: u64,
    },
    /// The original is not the file that was read.
    SourceChanged,
    /// Another program does not let the original be replaced.
    InUse,
    Cancelled,
    /// The streams could not be copied or the result failed its checks. An
    /// exact cut may still work.
    Unreliable(String),
    Failed(String),
}

impl CutError {
    /// The message for problems the user can do something about.
    pub fn message_key(&self) -> Option<&'static str> {
        Some(match self {
            Self::TooShort | Self::InvalidRanges => "action.trimTooShort",
            Self::NothingToCut => "action.trimNothing",
            Self::SourceChanged => "action.trimInterrupted",
            Self::InUse => "action.trimInUse",
            Self::NoSpace { .. } => "action.trimNoSpace",
            Self::Unreliable(_) => "action.trimUnreliable",
            Self::InvalidRequest(_) | Self::Cancelled | Self::Failed(_) => return None,
        })
    }

    fn from_ffmpeg(error: String) -> Self {
        if error == CANCELLED {
            Self::Cancelled
        } else {
            Self::Failed(error)
        }
    }
}

impl fmt::Display for CutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidRanges => f.write_str("The parts to keep are not valid."),
            Self::InvalidRequest(why) => f.write_str(why),
            Self::TooShort => f.write_str("A part is too short."),
            Self::NothingToCut => f.write_str("There is nothing to remove."),
            Self::NoSpace { needed, available } => write!(
                f,
                "Not enough disk space: {needed} bytes needed, {available} available."
            ),
            Self::SourceChanged => f.write_str("The video changed while it was being cut."),
            Self::InUse => f.write_str("Another program is using the video."),
            Self::Cancelled => f.write_str(CANCELLED),
            Self::Unreliable(why) => write!(f, "The cut is not reliable: {why}"),
            Self::Failed(why) => f.write_str(why),
        }
    }
}

impl From<std::io::Error> for CutError {
    fn from(error: std::io::Error) -> Self {
        Self::Failed(error.to_string())
    }
}

/// Things worth telling about a cut that went well.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CutWarning {
    /// Some tracks do not fit in the result: data, covers, some subtitles.
    TracksDropped,
    /// A gap had no keyframe of its own and could not be removed.
    GapKept,
}

#[derive(Debug, Clone, Serialize)]
pub struct CutReport {
    /// In the order of the pieces.
    pub outputs: Vec<PathBuf>,
    /// Where the original is now, if it was replaced.
    pub backup: Option<PathBuf>,
    /// Lets a later start finish or revert the replacement. Whoever publishes
    /// it deletes this file once the change can be undone.
    #[serde(skip)]
    pub note: Option<PathBuf>,
    pub warnings: Vec<CutWarning>,
    /// What was really kept. A fast cut starts pieces earlier than asked.
    pub pieces: Vec<KeepRange>,
}

/// What a cut borrows from the rest of the app.
pub struct CutContext<'a> {
    pub tools: &'a FfmpegTools,
    /// Only asked for by exact cuts: finding out can take seconds.
    pub video_backends: &'a (dyn Fn() -> Result<Vec<VideoBackendCapability>, String> + Sync),
    /// Folder that receives the original when it is replaced. Must be in the
    /// same volume, since the file is renamed and not copied.
    pub backup_dir: &'a Path,
    /// Goes in the names of the temporary files, so that whoever gave it can
    /// find them if the app dies. May be empty.
    pub temp_tag: &'a str,
    pub cancel: &'a AtomicBool,
    /// From 0 to 1, never backwards. Can be called from other threads.
    pub on_progress: &'a (dyn Fn(f32) + Sync),
}

/// One file to write: the pieces of the source it is made of.
struct PlannedFile {
    pieces: Vec<KeepRange>,
    spans: Vec<Span>,
}

impl PlannedFile {
    fn new(pieces: Vec<KeepRange>, duration_ms: u64) -> Self {
        let spans = pieces
            .iter()
            .map(|piece| Span {
                start: piece.start_ms as f64 / 1000.0,
                end: (piece.end_ms + ranges::MIN_PIECE_MS < duration_ms)
                    .then_some(piece.end_ms as f64 / 1000.0),
            })
            .collect();
        Self { pieces, spans }
    }

    fn seconds(&self) -> f64 {
        self.pieces.iter().map(seconds_of).sum()
    }
}

fn seconds_of(piece: &KeepRange) -> f64 {
    (piece.end_ms - piece.start_ms) as f64 / 1000.0
}

pub fn prepare(request: &CutRequest, context: &CutContext<'_>) -> Result<PreparedCut, CutError> {
    request.check()?;
    let path = Path::new(&request.source);
    let original = Fingerprint::of(path)?;
    if matches!(request.destination, CutDestination::ReplaceOriginal { .. }) {
        // Better now than after minutes of work.
        while_held(is_open_elsewhere, || files::check_can_be_renamed(path)).map_err(|error| {
            if files::is_in_use(&error) {
                CutError::InUse
            } else {
                error.into()
            }
        })?;
    }
    let source = SourceInfo::read(context.tools, path).map_err(CutError::Failed)?;

    let (files, gap_kept) = plan_files(request, context.tools, &source)?;
    let method = Method::choose(request, context)?;
    let container = match method {
        Method::Copy => Container::for_copy(&source),
        Method::Encode { .. } => Container::for_encode(&source),
    };

    let folder = match &request.destination {
        CutDestination::Folder { path } => PathBuf::from(path),
        _ => path.parent().unwrap_or(Path::new(".")).to_path_buf(),
    };
    std::fs::create_dir_all(&folder)?;
    let kept: f64 = files.iter().map(PlannedFile::seconds).sum();
    let needed = space::required(
        source.media.size_bytes,
        kept,
        source.duration,
        files.iter().any(|file| file.spans.len() > 1),
    );
    if let Some(available) = space::available(&folder).filter(|free| *free < needed) {
        return Err(CutError::NoSpace { needed, available });
    }

    let from_the_start = files
        .iter()
        .any(|file| file.spans.iter().any(|span| span.start <= 0.0));
    let is_hidden = |track: &Track| {
        source
            .starts_hidden(track, context.tools, path)
            .map_err(CutError::Failed)
    };
    let is_copy = matches!(method, Method::Copy);
    let starts_hidden =
        is_copy && container.is_mov_family() && from_the_start && is_hidden(&source.video)?;
    let mut skips_sound = false;
    if !is_copy && !request.drop_audio && is_mov_family(&source) {
        for track in &source.tracks {
            skips_sound |= track.kind == TrackKind::Audio && is_hidden(track)?;
        }
    }

    let mut selection = select_tracks(&source, container);
    if request.drop_audio {
        selection.drop_audio();
    }
    let mut work = Work {
        path,
        source: &source,
        container,
        selection,
        space: Workspace::new(folder, context.temp_tag),
        context,
        starts_hidden,
        skips_sound,
        needed,
        total: kept,
        done: 0.0,
        current: 0.0,
    };
    let results = method.run(&mut work, &files)?;

    let mut warnings = Vec::new();
    if work.selection.dropped_any {
        warnings.push(CutWarning::TracksDropped);
    }
    if gap_kept {
        warnings.push(CutWarning::GapKept);
    }
    let pieces = files.into_iter().map(|file| file.pieces).collect();
    Ok(PreparedCut::new(
        request,
        original,
        work.space,
        container,
        results,
        pieces,
        context.backup_dir,
        warnings,
    ))
}

/// Resolves the ranges into files. For a stream copy, pieces are moved to the
/// keyframe where they will really start.
fn plan_files(
    request: &CutRequest,
    tools: &FfmpegTools,
    source: &SourceInfo,
) -> Result<(Vec<PlannedFile>, bool), CutError> {
    let duration_ms = source.media.duration_ms;
    let mut keep = if request.any_order {
        ranges::check_clips(&request.keep, duration_ms)?
    } else {
        ranges::normalize(&request.keep, duration_ms)?
    };
    let joined = request.output == CutOutput::Joined;
    // Clips can repeat something on purpose, and leave nothing out.
    let removes = joined && !request.any_order;
    if removes {
        keep = ranges::merge_inseparable(keep).0;
    } else if joined {
        keep = ranges::merge_continued(keep);
    }
    if removes
        && request.drop_audio
        && source.has_audio()
        && ranges::complement(&keep, duration_ms).is_empty()
    {
        let whole = KeepRange {
            start_ms: 0,
            end_ms: duration_ms,
            name: keep[0].name.clone(),
        };
        return Ok((vec![PlannedFile::new(vec![whole], duration_ms)], false));
    }
    let mut gap_kept = false;
    if request.precision == CutPrecision::Keyframe {
        if removes && ranges::complement(&keep, duration_ms).is_empty() {
            return Err(CutError::NothingToCut);
        }
        for piece in &mut keep {
            let at = piece.start_ms as f64 / 1000.0;
            let keyframe = source
                .keyframe_before(tools, Path::new(&request.source), at)
                .map_err(CutError::Failed)?;
            piece.start_ms = to_ms(keyframe);
        }
        if removes {
            (keep, gap_kept) = ranges::merge_inseparable(keep);
        }
    }
    if removes && ranges::complement(&keep, duration_ms).is_empty() {
        // Either nothing was asked for, or no gap could be removed.
        return Err(if gap_kept || request.precision == CutPrecision::Keyframe {
            CutError::Unreliable("There is no keyframe where the cut starts.".into())
        } else {
            CutError::NothingToCut
        });
    }
    let files = if joined {
        vec![PlannedFile::new(keep, duration_ms)]
    } else {
        keep.into_iter()
            .map(|piece| PlannedFile::new(vec![piece], duration_ms))
            .collect()
    };
    Ok((files, gap_kept))
}

/// A disk that filled up halfway makes ffmpeg fail, or leaves a broken file,
/// and neither says anything about the video.
fn explain_full_disk(error: CutError, needed: u64, available: Option<u64>) -> CutError {
    /// With less than this left, another program used up the margin.
    const FULL: u64 = 4 * 1024 * 1024;
    let (CutError::Failed(why) | CutError::Unreliable(why)) = &error else {
        return error;
    };
    if why.contains("No space left on device") || available.is_some_and(|free| free < FULL) {
        return CutError::NoSpace {
            needed,
            available: available.unwrap_or(0),
        };
    }
    error
}

enum Method {
    Copy,
    Encode {
        plan: crate::batch::video_backend::VideoEncodingPlan,
        keep_metadata: bool,
    },
}

impl Method {
    fn choose(request: &CutRequest, context: &CutContext<'_>) -> Result<Self, CutError> {
        let CutPrecision::Exact { video } = &request.precision else {
            return Ok(Self::Copy);
        };
        if video.codec == VideoCodec::Copy {
            return Err(CutError::InvalidRequest(
                "An exact cut has to re-encode the video.",
            ));
        }
        let backends = (context.video_backends)().map_err(CutError::Failed)?;
        let mut video = video.clone();
        if request.drop_audio {
            video.audio = AudioMode::Drop;
        }
        Ok(Self::Encode {
            plan: resolve_video_encoding(&video, &backends).map_err(CutError::Failed)?,
            keep_metadata: video.keep_metadata,
        })
    }

    fn run(&self, work: &mut Work<'_>, files: &[PlannedFile]) -> Result<Vec<PathBuf>, CutError> {
        match self {
            Self::Copy => work
                .write_all(files, &Pieces::Copied)
                .map_err(|error| match error {
                    // ffmpeg refusing to copy a stream says nothing against
                    // re-encoding it.
                    CutError::Failed(why) => CutError::Unreliable(why),
                    other => other,
                }),
            Self::Encode {
                plan,
                keep_metadata,
            } => {
                let mut current = 0;
                let mut attempted = HashSet::from([current]);
                loop {
                    let pieces = Pieces::Encoded {
                        attempt: &plan.attempts[current],
                        keep_metadata: *keep_metadata,
                    };
                    // Pieces of one file must come from the same encoder, so
                    // another attempt starts from the beginning.
                    let error = match work.write_all(files, &pieces) {
                        Err(CutError::Failed(error)) => error,
                        // There is nothing better to offer than this.
                        Err(CutError::Unreliable(why)) => return Err(CutError::Failed(why)),
                        other => return other,
                    };
                    let Some(next) = next_attempt_index(plan, current, &error, &attempted) else {
                        return Err(CutError::Failed(error));
                    };
                    attempted.insert(next);
                    current = next;
                }
            }
        }
    }
}

/// How the pieces of one attempt are written.
enum Pieces<'a> {
    Copied,
    Encoded {
        attempt: &'a VideoEncodeAttempt,
        keep_metadata: bool,
    },
}

struct Work<'a> {
    path: &'a Path,
    source: &'a SourceInfo,
    container: Container,
    selection: TrackSelection,
    space: Workspace,
    context: &'a CutContext<'a>,
    /// See [`Target::starts_hidden`].
    starts_hidden: bool,
    /// See [`Target::skips_sound`].
    skips_sound: bool,
    /// Bytes this cut was expected to write.
    needed: u64,
    /// Seconds of video to write, and those already written.
    total: f64,
    done: f64,
    /// Seconds of the file being written.
    current: f64,
}

impl Work<'_> {
    fn write_all(
        &mut self,
        files: &[PlannedFile],
        pieces: &Pieces<'_>,
    ) -> Result<Vec<PathBuf>, CutError> {
        self.space.clear();
        self.done = 0.0;
        let mut results = Vec::with_capacity(files.len());
        for file in files {
            self.current = file.seconds();
            let written = self.write(file, pieces);
            results.push(written.map_err(|error| {
                // Asked while the temporary files still take their space.
                explain_full_disk(error, self.needed, space::available(self.space.folder()))
            })?);
            self.done += file.seconds();
        }
        (self.context.on_progress)(1.0);
        Ok(results)
    }

    fn write(&mut self, file: &PlannedFile, pieces: &Pieces<'_>) -> Result<PathBuf, CutError> {
        let output = self.space.temporary(self.container.extension());
        let expected = |spans: std::ops::Range<usize>, audio| Expected {
            source: self.source,
            pieces: file.pieces[spans]
                .iter()
                .map(|piece| (piece.start_ms as f64 / 1000.0, piece.end_ms as f64 / 1000.0))
                .collect(),
            audio,
        };
        let audio = self.audio_tracks(pieces);
        let whole = expected(0..file.spans.len(), &audio);

        if let [span] = file.spans[..] {
            let report = |fraction| self.report(fraction * 0.95);
            self.write_span(span, file.seconds(), false, pieces, &output, &report)?;
            let duration = whole.check_structure(self.context.tools, &output)?;
            check_playback(
                self.context.tools,
                &output,
                duration,
                &[],
                self.context.cancel,
            )?;
            return Ok(output);
        }

        // Copying takes as long to join as to split; encoding hides the join.
        let split_share = match pieces {
            Pieces::Copied => 0.5,
            Pieces::Encoded { .. } => 0.9,
        };
        let segments: Vec<PathBuf> = file
            .spans
            .iter()
            .map(|_| {
                self.space
                    .temporary(if self.starts_hidden { "mov" } else { "mkv" })
            })
            .collect();
        self.write_segments(file, pieces, &segments, split_share)?;

        let mut joins = Vec::with_capacity(segments.len());
        let mut length = 0.0;
        for (index, segment) in segments.iter().enumerate() {
            length +=
                expected(index..index + 1, &audio).check_structure(self.context.tools, segment)?;
            joins.push(length);
        }
        joins.pop();

        let list = self.space.list_of(&segments)?;
        self.run(
            &list,
            &output,
            self.join_arguments(pieces),
            file.seconds(),
            &|fraction| self.report(split_share + (0.95 - split_share) * fraction),
        )?;
        for segment in &segments {
            let _ = std::fs::remove_file(segment);
        }
        let duration = whole.check_structure(self.context.tools, &output)?;
        check_playback(
            self.context.tools,
            &output,
            duration,
            &joins,
            self.context.cancel,
        )?;
        Ok(output)
    }

    /// Writes every span to its segment. Copies go two at a time, which keeps
    /// the disk busier; encoders already use the whole machine, and graphics
    /// cards limit how many can run.
    fn write_segments(
        &self,
        file: &PlannedFile,
        pieces: &Pieces<'_>,
        segments: &[PathBuf],
        share: f64,
    ) -> Result<(), CutError> {
        let workers = match pieces {
            Pieces::Copied => 2,
            Pieces::Encoded { .. } => 1,
        };
        let next = AtomicUsize::new(0);
        let failed = AtomicBool::new(false);
        let written = Mutex::new(vec![0.0; segments.len()]);
        let work = || {
            while !failed.load(Ordering::Relaxed) {
                let index = next.fetch_add(1, Ordering::Relaxed);
                let Some(segment) = segments.get(index) else {
                    break;
                };
                let seconds = seconds_of(&file.pieces[index]);
                // Reported with the lock held, so it never goes backwards.
                let report = |fraction: f64| {
                    let mut written = written.lock().unwrap_or_else(PoisonError::into_inner);
                    written[index] = fraction * seconds;
                    self.report(written.iter().sum::<f64>() / file.seconds() * share);
                };
                let span = file.spans[index];
                self.write_span(span, seconds, true, pieces, segment, &report)
                    .inspect_err(|_| failed.store(true, Ordering::Relaxed))?;
            }
            Ok(())
        };
        std::thread::scope(|scope| {
            let handles: Vec<_> = (0..workers).map(|_| scope.spawn(work)).collect();
            handles.into_iter().try_for_each(|handle| {
                handle
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
        })
    }

    fn write_span(
        &self,
        span: Span,
        seconds: f64,
        is_segment: bool,
        pieces: &Pieces<'_>,
        output: &Path,
        report: &dyn Fn(f64),
    ) -> Result<(), CutError> {
        let tracks = self.tracks(pieces);
        let target = self.target(&tracks, is_segment);
        let mut arguments = match pieces {
            Pieces::Copied => copy_span(span, &target),
            Pieces::Encoded { attempt, .. } => encode_span(span, attempt, &target),
        };
        if !is_segment {
            arguments.output.extend(self.hevc_tag(pieces));
        }
        self.run(self.path, output, arguments, seconds, report)
    }

    fn join_arguments(&self, pieces: &Pieces<'_>) -> Arguments {
        let tracks = self.tracks(pieces);
        let (keep_metadata, faststart) = match pieces {
            // Moving the index to the front would write everything once more,
            // and a local file gains nothing from it.
            Pieces::Copied => (true, false),
            Pieces::Encoded {
                attempt,
                keep_metadata,
            } => (*keep_metadata, wants_faststart(attempt)),
        };
        let mut arguments = join(
            &self.path.to_string_lossy(),
            &self.target(&tracks, false),
            keep_metadata,
            faststart,
        );
        arguments.output.extend(self.hevc_tag(pieces));
        arguments
    }

    fn hevc_tag(&self, pieces: &Pieces<'_>) -> Vec<String> {
        let is_hevc = match pieces {
            Pieces::Copied => self.source.video.codec == "hevc",
            Pieces::Encoded { attempt, .. } => {
                attempt.output_flags.iter().any(|flag| flag == "hvc1")
            }
        };
        apple_hevc_tag(self.container, is_hevc)
    }

    fn tracks(&self, pieces: &Pieces<'_>) -> Vec<container::MappedTrack> {
        let without_audio = matches!(
            pieces,
            Pieces::Encoded { attempt, .. } if attempt.audio == AudioMode::Drop
        );
        self.selection
            .tracks
            .iter()
            .filter(|track| !(without_audio && track.kind == TrackKind::Audio))
            .cloned()
            .collect()
    }

    fn audio_tracks(&self, pieces: &Pieces<'_>) -> Vec<usize> {
        self.tracks(pieces)
            .iter()
            .filter(|track| track.kind == TrackKind::Audio)
            .map(|track| track.source_index)
            .collect()
    }

    fn target<'t>(&'t self, tracks: &'t [container::MappedTrack], is_segment: bool) -> Target<'t> {
        Target {
            container: self.container,
            tracks,
            is_segment,
            starts_hidden: self.starts_hidden,
            skips_sound: self.skips_sound,
            source: self.source,
        }
    }

    /// `fraction` of the current file is done.
    fn report(&self, fraction: f64) {
        let written = self.done + self.current * fraction;
        (self.context.on_progress)((written / self.total) as f32);
    }

    fn run(
        &self,
        input: &Path,
        output: &Path,
        arguments: Arguments,
        seconds: f64,
        report: &dyn Fn(f64),
    ) -> Result<(), CutError> {
        if self.context.cancel.load(Ordering::Relaxed) {
            return Err(CutError::Cancelled);
        }
        self.context
            .tools
            .encode(EncodeRequest {
                input,
                output,
                input_flags: &arguments.input,
                output_flags: &arguments.output,
                total_duration: Some(seconds),
                cancel: self.context.cancel,
                on_progress: &|fraction| report(f64::from(fraction)),
            })
            .map_err(CutError::from_ffmpeg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disk_that_fills_up_is_not_blamed_on_the_video() {
        let full = CutError::NoSpace {
            needed: 9,
            available: 0,
        };
        let failed = "ffmpeg failed: av_interleaved_write_frame(): No space left on device";
        let error = CutError::Failed(failed.into());
        assert_eq!(explain_full_disk(error, 9, Some(0)), full);
        // Written without complaint, but cut short.
        let error = CutError::Unreliable("It lasts 3 s instead of 9 s.".into());
        assert_eq!(explain_full_disk(error.clone(), 9, Some(0)), full);

        assert_eq!(explain_full_disk(error.clone(), 9, Some(1 << 30)), error);
        assert_eq!(explain_full_disk(error.clone(), 9, None), error);
        let cancelled = explain_full_disk(CutError::Cancelled, 9, Some(0));
        assert_eq!(cancelled, CutError::Cancelled);
    }
}

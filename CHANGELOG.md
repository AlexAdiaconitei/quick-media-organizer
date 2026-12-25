# Changelog

This file records user-visible changes. Before publishing a version, move its
entries out of `Unreleased` and into a `## [x.y.z]` section.

## [Unreleased]

### Added

- Added a landing page and documentation site, published to GitHub Pages from
  `gh-pages/` and linked from the README.
- Added `QMO_DATA_DIR`, which keeps settings, logs, caches and the WebView2
  profile in a folder of your choice, separate from the installed app.
- Added a "Detect again" button to the batch video settings, for when the
  graphics driver or FFmpeg has changed.
- Added support for `.mts`, `.m2ts`, `.ts`, `.webm` and `.mpg` videos. Trimming a
  camera stream saves it as `.mp4`, or as `.mkv` when MP4 cannot hold it.
- Added `Alt+[` and `Alt+]` to set the video trim points from any focus,
  including the name field.
- HEIC and TIFF photos are now shown on Windows, through a JPEG copy in the cache
  folder. It needs FFmpeg; the original is not touched.
- Videos now show their capture date, dimensions and length.

### Changed

- The batch grid shows thumbnails of photos, HEIC files and videos, made in the
  background, instead of loading every original. Albums with thousands of files
  scroll smoothly.
- Opening a folder is faster, and no longer goes into `_deleted/` or the app's own
  folders.
- The window no longer freezes while a folder is scanned, a video is trimmed or
  previewed, or FFmpeg is checked.
- Starting the app no longer runs test encodes. Video encoders are checked the
  first time batch optimization is opened, all vendors at once, and the result
  is remembered until FFmpeg changes.
- An interrupted batch job is restored after the window appears.
- Trimming no longer copies the whole original first: it is moved to the backup
  folder once the trimmed video has been checked.
- A trimmed video starts at the keyframe before the marker, and the app says so
  when that is noticeably earlier.
- Trimming says when some extra track of the video, such as sensor data, was left
  out.
- The help and the shortcut bar now list every shortcut, including `Delete`, the
  trim keys and `Esc`.

### Fixed

- Batch conversion no longer leaves photos sideways, upside down or mirrored when
  it keeps their metadata: the pixels came out upright, but the file still asked
  viewers to turn them.
- Converting a TIFF photo no longer stops the whole batch when it keeps its
  metadata.
- Batch conversion can limit the size of HEIC photos taken with a phone, which
  always failed. A version of FFmpeg that only reads a piece of them is reported
  as an error instead.
- Trimming a video no longer leaves seconds of sound without a picture at the
  start.
- A trimmed video that is too long, out of sync or does not play is discarded
  instead of replacing the original.
- A trimmed video keeps its capture date, the tags that Android phones write and,
  on Windows, the creation date of the file.
- Undoing a trim never deletes a trimmed video that was edited afterwards, nor
  another file that took the name of the original: it stays under a free name.
- Videos whose sound starts late, and videos already trimmed on a phone, are no
  longer refused, and what was hidden at their end does not come back.
- Trimming a video that another program has open is refused right away, with an
  explanation.
- A video preview interrupted halfway is no longer reused as if it were
  complete.
- The destination folder stays active until `Esc` or another folder is chosen,
  instead of being cancelled after every file and every skip.
- Closing a dialog with `Esc` no longer cancels the destination folder too.
- The documented `Delete` key now moves the file to `_deleted/` when no name is
  being typed.
- `[`, `]` and `Esc` work after clicking the video or a button.
- Pressing the arrows quickly can no longer leave a different file on screen
  from the one the next action applies to.

## [0.2.0] - 2026-08-29

### Added

- Added batch image and video optimization with format, quality, resolution,
  frame-rate and metadata controls.
- Added a Standard installer with FFmpeg and FFprobe included, plus a smaller
  Lite installer that uses an FFmpeg installation from `PATH`.
- Added per-fork in-app updates, signed update artifacts and links back to the
  repository that built the application.
- Added keyboard-first batch settings, progress reporting and cancellation.

### Changed

- Improved scanning, thumbnail loading and media caches for large folders.
- Preserved EXIF metadata when converting images.
- Moved the frontend toolchain to pnpm and made `pnpm dev` start the desktop
  application.
- Batch optimization now shows the folder it is working on and opens on the one
  the editor has open, with a "Change folder" button to point it elsewhere. The
  panel also follows the editor when the open folder changes, which it did not
  do when the folder was opened after the application started.
- Added Windows and Linux checks, installer startup smoke tests and guarded
  release publication.

### Fixed

- Prevented source-file loss when conversion, cleanup or cancellation fails.
- Fixed stalled batch jobs, unbounded caches and temporary-file cleanup.
- Fixed trimmed-file navigation and opening results in the default application.
- Fixed FFmpeg discovery outside the process `PATH` and suppressed console
  windows on Windows.
- Fixed application startup when updater signing keys are not configured.
- The first-run welcome screen no longer comes back after it was dismissed for
  good. Settings are written atomically and read field by field, so an
  interrupted write or one unreadable value no longer resets every preference,
  which also cost favourite folders and the saved batch settings. A settings
  file that cannot be parsed at all is kept as `settings.json.corrupt` instead
  of being overwritten.
- Fixed the batch folder picker pulling in subfolders by default.
- "Include subfolders" in batch optimization now re-scans the folders already
  loaded, so the item count changes when the switch is flipped. It previously
  only affected the next folder added, which made it look inert.
- Recursive batch scans no longer queue the output subfolder, so files produced
  by an earlier run are not optimized again.
- The video encoder dropdown now lists hardware encoders that were detected but
  cannot be used, together with the reason, instead of hiding them. A machine
  with a GPU no longer looks like it only has a CPU encoder.
- Hardware encoders are no longer reported as unavailable on computers that do
  have them. The detection probe encoded a 64x64 frame, which is below the
  minimum frame size NVENC, Quick Sync and AMF accept, so every GPU failed the
  check. The probe now uses a frame large enough for all of them, retries at
  720p for encoders with a higher minimum, and waits longer for a cold GPU
  driver to initialise.
- Fixed arrow-key navigation being swallowed by the focused rename field.
- Fixed the progress counter not decreasing when navigating backwards.
- Moved toasts clear of the toolbar buttons and made every toast dismissible.

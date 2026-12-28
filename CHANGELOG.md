# Changelog

This file records user-visible changes. Before publishing a version, move its
entries out of `Unreleased` and into a `## [x.y.z]` section.

## [Unreleased]

### Changed

- The Standard installer for macOS now includes FFmpeg 9.1, which converts and
  resizes iPhone HEIC photos whole.

## [1.0.0] - 2026-12-28

A new look for the whole app, a list of your folders, a grid, and a video editor.

**This version is only for Windows.** On macOS, 0.2.0 is still the latest one: 1.0.0
could not be tested there yet, and will come in a later version.

### Changed — BREAKING

- Queue position and undo history are now kept with the app's own data instead
  of a `.quick-media-organizer` folder inside each album. Existing sessions are
  moved the first time each folder is opened. Only `_deleted` and the backups
  of replaced files stay in the album.
- The backups of trims and batches now share one folder,
  `.quick-media-organizer/backups/`. Existing ones are moved there when their
  album is opened, and can still be undone. The folder is hidden on Windows and
  goes away when it is empty.
- After opening an album with this version, going back to 0.2.0 cannot undo what
  was done before: its history is no longer in the album, and its backups may be
  in the new folder. No original is lost: they stay in
  `.quick-media-organizer/backups/` inside the album, and this version can still
  undo.
  **Before updating:** nothing has to be done. If you may go back to 0.2.0, undo first
  what you want to undo.

### Added

- Added a landing page and documentation site, published to GitHub Pages from
  `gh-pages/` and linked from the README.
- Added `QMO_DATA_DIR`, which keeps settings, logs, caches and the WebView2
  profile in a folder of your choice, separate from the installed app.
- The app now remembers every folder you work on, with its position, counters and
  undo history. A folder that was moved or changed drive letter can be pointed
  to its new place without losing any of it.
- Added Home, the list of your folders with their progress and when you last opened
  them. From there you can open, add, pin, rename, locate, show in the file
  explorer or remove them from the list, with the mouse or the keyboard. Folders
  can also be dropped on it, and the arrow of the header goes back to it at any
  moment.
- Every screen shows how the jobs are going, in the header. It opens a list where
  each one can be followed, cancelled, tried again or have its result opened.
- Added a "Detect again" button to the batch video settings, for when the
  graphics driver or FFmpeg has changed.
- Added support for `.mts`, `.m2ts`, `.ts`, `.webm` and `.mpg` videos. Trimming a
  camera stream saves it as `.mp4`, or as `.mkv` when MP4 cannot hold it.
- Videos this computer cannot play directly, such as HEVC without its Windows
  extension, now play in a light 540p version. It starts playing while the rest
  is being made, and it can be cancelled and continued.
- Added a setting for how much disk space video previews may use (5 GB unless
  changed).
- Added `Alt+[` and `Alt+]` to set the video trim points from any focus,
  including the name field.
- Several batch jobs can wait in line. They run one after another, and each can
  be cancelled on its own.
- A job shows how much of it is done, its speed and the time left.
- A job whose disk is disconnected waits for it instead of failing, also after a
  restart, and the other jobs go on. It can be tried again or cancelled, and what
  it had already done can still be undone.
- HEIC and TIFF photos are now shown on Windows, through a JPEG copy in the cache
  folder. It needs FFmpeg; the original is not touched.
- Videos now show their capture date, dimensions and length.
- Added a full screen video editor to remove parts of a video, such as the
  warm-up and the break of a match, and export the rest as one new file. It opens
  with `E` or `Alt+E` in a folder, from the trim panel, or with "Edit a video…" on
  Home, without adding any folder.
- The editor plays the result before exporting it, and shows the length and
  approximate size it will have, and which parts start earlier in a fast cut.
- Exporting can be fast, without re-encoding, or exact, compress the video at the
  same time, and save it anywhere or replace the original, which asks first and
  keeps a backup.
- Cuts that have not been exported are saved as they are made. They are there when
  you open the video again, also after moving or renaming it, and the app warns you
  if the video has changed since.
- The editor can also take clips out of a video, one file for each. Clips can
  overlap, and be duplicated, renamed, played and put in another order. All of them
  or only the chosen ones are exported, apart or joined in one video in the order of
  the list. If one fails the others go on, and it can be tried again alone. Clips are
  saved next to the cuts of the same video, and neither changes the other.
- Added a grid with the whole folder, opened with `G`, `Alt+G` or the switch in the
  header, on the file you were looking at. It filters by photos, videos, Live Photos,
  pending and done, searches by name, and sorts by date taken, name, date modified,
  size or length in both directions, with a heading for each day. The size of the
  thumbnails can be changed.
- Files in the grid are selected with the mouse, with a box or with the keyboard.
  `Enter` opens one in Review, and `E` opens a video in the editor.
- Many files can be moved, renamed or deleted at once from the grid. Drag the selection
  to a folder of the new panel, which has your favorite folders, the recent ones and
  all of them, or use `M`, `F2` and `Delete`. Renaming uses a counter and shows the
  new names first. If one file fails, all of them go back, and one `Ctrl+Z` undoes
  everything.
- Keys `1` to `9` move files to your favorite folders, in the grid and also in Review
  when you are not typing a name.
- In those actions, files such as `.xmp` or `.aae` go with the photo of their name.
- The selection of the grid can be sent to batch optimize with `Ctrl+B`.
- Added a Storage section to the options. It shows what the app keeps, where and
  how much, clears the cache except what is on screen, and deletes the backups of
  replaced originals that are no longer in the undo history. Until now nothing ever
  deleted those. The ones that some undo or job still needs are never deleted. Cuts
  and clips that were not exported are listed apart and are not deleted from there.
- The shortcut bar can be folded, and stays that way.
- The video editor has its own sound button and volume next to the play button, also
  with `M`. They do not change the option for playing videos with sound.
- Videos and clips can be exported without sound, also the whole video with nothing
  else removed.
- Videos in Review have controls with the look of the app: position, speed, volume and
  full screen, and buttons to go back or forward 10 seconds, which the editor has too.
  With the focus on the video, `Space`, the arrows, `Home`, `End`, `M` and
  `F` work too.

### Changed

- The whole app has a new look, the same on every screen, with icons in its buttons.
  The keys are the same. The most used actions of Review (save, choose a folder,
  skip, delete and undo) are now buttons too, next to the name.
- Review says where the file will be saved, and which characters of a name will be
  left out, before you press `Enter`. The photo arrives from the side that tells what
  was done, and undoing brings it back from where it left.
- The folder picker shows in grey what `Tab` will complete.
- In the grid and in batch optimize, a button next to each day selects all of it.
- The less used settings of batch optimize and the notes of the trim panel are folded.
- The language is changed on Home or in the options, and no longer from the header of
  the other screens.
- Batch optimize is now a screen instead of a dialog with three steps. The files,
  the settings and the jobs are in sight at once, more jobs can be added while one
  runs, and you can leave at any moment.
- Batch optimize uses the same grid, so files can also be searched, filtered,
  sorted and selected with a box there. Files hidden by a filter stay selected, and
  the screen says so.
- Replacing the originals in a batch is asked about each time, and is no longer
  remembered for the next one. If you add other files afterwards, it asks again.
- Errors stay until you close them and say what to do. They have their own place at
  the bottom, and no message covers what you are using.
- The shortcut bar only lists what can be done with the file on screen.
- The app can be used with the keyboard alone: what has the focus is always marked,
  dialogs keep it inside and give it back when they close. Texts have more contrast,
  names for screen readers were completed, and the reduced motion setting of the
  system is respected.
- Holding `Enter` down no longer saves more than one file.
- You can keep organizing while a job runs. Only the files it is using cannot be
  renamed, moved, deleted or restored until it is done with them, and the app
  says so if you try.
- When a job ends, its new files join the open queue and you stay on the file you
  were looking at.
- A folder cannot be taken off the list, nor located elsewhere, while it has jobs
  in progress.
- The app always starts on Home instead of reopening the last folder. `Enter`
  opens the last one.
- The welcome screen appears once, only when there are no folders yet, however it
  is closed. It is in Help afterwards.
- The window shows the logo from its first moment instead of a white or empty
  screen. If starting takes over 10 seconds, it offers to retry and to see the
  log.
- The batch grid shows thumbnails of photos, HEIC files and videos, made in the
  background, instead of loading every original. Albums with thousands of files
  scroll smoothly.
- Opening a folder goes through it once, without entering `_deleted/` or the app's
  own folders, and shows the first file without waiting for the dates of all of
  them. If they take longer, the rest of the queue is sorted when they arrive: the
  file on screen stays, and nothing is skipped.
- Videos are sorted by the date they were recorded instead of the one they were
  modified.
- Video previews moved from the roaming profile to the local cache folder.
- The preview always tries the original video first, then a copy in another
  container, and then the light version. A failed preview now says why.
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
- The help now lists every shortcut, including `Delete`, the trim keys and `Esc`.

### Fixed

- Closing Options no longer reloads the folder and the video on screen when nothing
  about the folder was changed.
- Nothing is cut off nor scrolls sideways in the smallest window, 900×600.
- With the controls below, the picture no longer disappears in a small window.
- If the app is closed or crashes while a trimmed video takes the place of the
  original, opening the album again completes the trim, which can be undone, or
  puts the original back.
- Originals that an interrupted batch or undo left under a hidden name can be
  recovered from the Storage section, instead of showing up as odd files in the
  queue. Abandoned temporary files are deleted when their album is opened.
- Before a batch replaces files from several folders, the app now lists every
  folder where the originals are kept, not only the first one.
- The welcome screen no longer flashes at every start, nor comes back when "Don't
  show again" was not ticked.
- `Esc` closes Help and Options when they are opened from the welcome screen.
- A message that appears twice in a short time stays as long as it should.
- Cleaning up video previews no longer deletes the one being watched or just
  made, even when it is larger than the limit.
- A video whose picture cannot be decoded no longer plays only its sound.
- Leaving a video, or closing the app, now stops the FFmpeg work started for it.
- Cancelling now also stops an FFmpeg installed with Chocolatey, which went on until
  it had finished.
- Going on with an interrupted job no longer leaves a hidden half-written file in the
  album when an antivirus was reading it.
- While the app was still starting, it could take the keyboard away from an open
  dialog, so a folder being typed ended up as the file name, and could replace the
  folder you had just opened with the last one.
- Batch conversion no longer leaves photos sideways, upside down or mirrored when
  it keeps their metadata: the pixels came out upright, but the file still asked
  viewers to turn them.
- Converting a TIFF photo no longer stops the whole batch when it keeps its
  metadata.
- Batch conversion can limit the size of HEIC photos taken with a phone, which
  always failed. A version of FFmpeg that only reads a piece of them is reported
  as an error instead.
- Opening a folder that fails no longer erases the undo history and counters of
  the folder that was open.
- A folder with nothing left to review opens as finished instead of failing, and
  one that is missing or disconnected says so.
- Moving an album no longer breaks its position, processed files and undo.
- Undoing a rename, a delete or a move no longer replaces a file that has taken
  the place of the original: it names the file and changes nothing. No other
  move can replace a file either.
- Undoing a trim or a batch conversion only deletes the resulting file if it is
  still the one the app wrote. Another file in the place of the original is kept
  under a free name, and the app says so.
- An undo whose files are gone no longer blocks the older ones, and one that was
  cut short is finished the next time.
- A batch no longer overwrites a file that appears under the name of its result
  while it works, nor replaces an original that changes meanwhile.
- Undoing a batch that replaced originals works from the folder it was started
  in, even if that folder was closed or another one was open when it finished.
- Opening the app twice no longer lets one window overwrite the history of the
  other: the second one says that it is already open and closes.
- Failing to save progress is now shown and retried instead of ignored, and a
  damaged session file is kept as a copy instead of being overwritten.
- Trimming a video no longer leaves seconds of sound without a picture at the
  start.
- A trimmed video that is too long, out of sync or does not play is discarded
  instead of replacing the original.
- A trimmed video keeps its capture date, the tags that Android phones write and,
  on Windows, the creation date of the file.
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
- If the app closes while a batch job is replacing a file, at any moment,
  reopening it finishes the replacement or puts the original back. It no longer
  stays hidden, nor is the file converted a second time.
- A job that cannot be saved no longer replaces originals, and the app says so.
- Replacing a file, or undoing it, no longer fails because something was reading
  that file for a moment, such as the app itself just after opening an album.
- A damaged file of an interrupted job is kept as a copy, and one from a newer
  version of the app is left alone. The app says so in both cases.
- A converted file never overwrites one that took its name while the job was
  running.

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

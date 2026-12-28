# Quick Media Organizer

**Organize thousands of phone photos and videos with your keyboard — no mouse required.**

<!-- badges:start -->
[![Documentation](https://img.shields.io/badge/docs-website-d4cfc7?style=flat&labelColor=101014)](https://alexadiaconitei.github.io/quick-media-organizer/)
[![Latest release](https://img.shields.io/github/v/release/AlexAdiaconitei/quick-media-organizer?style=flat&labelColor=101014&color=d4cfc7)](../../releases/latest)
[![CI](https://github.com/AlexAdiaconitei/quick-media-organizer/actions/workflows/ci.yml/badge.svg)](../../actions/workflows/ci.yml)
![MIT License](https://img.shields.io/badge/license-MIT-blue)
![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Windows-lightgrey)
![Tauri](https://img.shields.io/badge/built%20with-Tauri%202-orange)
<!-- badges:end -->

[🇪🇸 Leer en español](README.es.md)

<p align="center">
  <img src="docs/screenshots/welcome.png" alt="Welcome screen" width="720" />
</p>

---

## Why I built this

Honestly? **I needed it myself.**

I had a folder full of phone backups — thousands of `IMG_1234…` files mixed with videos — and every tool I tried felt slow, bloated, or wrong for the job. I didn't want a full photo library. I just wanted to **rename**, **sort into folders**, **trim the bad parts of videos**, and **move on** — as fast as possible, with my hands on the keyboard.

So I built **Quick Media Organizer**. It's not a startup pitch; it's a tool I use every day. I'm sharing it open source because I hope it helps someone else stuck with the same mess.

If it saves you time, I'd genuinely appreciate a [coffee ☕](https://buymeacoffee.com/ferran_vidal). It helps me keep improving it in my spare time.

---

## What it does

- **Rename** photos and videos in seconds with `Enter`
- **Move** files into subfolders like `gym/`, `trips/portugal/`, `paperwork/` with `Ctrl+F`
- **See the whole folder in a grid** with `G`: filter it, sort it, select with a box or
  the keyboard, and move, rename with a counter or delete many files at once
- **Trim videos losslessly** (FFmpeg stream copy — no re-encoding) before saving
- **Edit videos** with `E`: remove several parts, such as the break of a match, or take
  clips out, and export them fast without re-encoding or exactly where you marked, with or
  without sound
- **Watch each video** at up to 2×, jump 10 seconds and go full screen while you decide
- **Remember your folders**: Home lists them, each with the place where you stopped
  and its own undo history, which is still there after closing the app
- **Batch optimize** a whole folder: shrink videos to H.265/H.264/AV1 at the
  resolution you pick, or convert photos to JPEG/WebP/AVIF, into a new folder
- **Use the GPU automatically** for H.264/H.265/AV1 when FFmpeg and the device
  support NVENC, Quick Sync, AMF, VideoToolbox or VAAPI; failed GPU jobs retry
  safely on the CPU and record the fallback in the batch report
- **Estimate the converted size** from real three-second samples before starting
- **Keep organizing while a batch runs**, and resume an interrupted one after
  reopening the app; finished files stay finished and only pending files restart
- **Delete safely** to `_deleted/` inside your folder — the app never empties it, and
  `Ctrl+Z` brings the files back
- **Skip**, **navigate**, and **undo** without touching the mouse
- **Live Photos** (`.heic` + `.mov`) move, rename, and delete together
- Original **EXIF dates** and file timestamps are preserved — including
  through batch conversion, where the EXIF block is carried into the JPEG,
  PNG or WebP that comes out
- **Updates itself** from this repository's releases, with the release notes
  shown before you install

<p align="center">
  <img src="docs/screenshots/workspace.png" alt="Photo workspace with keyboard shortcuts" width="660" />
</p>

<p align="center">
  <img src="docs/screenshots/grid.png" alt="Grid with the photos and videos of a folder by day, and the panel of folders" width="660" />
</p>

<p align="center">
  <img src="docs/screenshots/workspace-video.png" alt="Video workspace with lossless trim controls" width="660" />
</p>

<p align="center">
  <img src="docs/screenshots/editor.png" alt="Video editor with two parts removed on the timeline" width="660" />
</p>

<p align="center">
  <img src="docs/screenshots/batch-select.png" alt="Batch optimize with a folder of clips and photos selected" width="660" />
</p>

<p align="center">
  <img src="docs/screenshots/batch-settings.png" alt="Batch settings: codec, quality, resolution, audio and output" width="620" />
</p>

<p align="center">
  <img src="docs/screenshots/batch-done.png" alt="Finished batch job showing the space saved per file" width="660" />
</p>

---

## Download

Get the latest release for your platform:

**[GitHub Releases →](../../releases)**

Windows (`.msi` / `.exe`) · macOS (`.dmg`): [0.2.0](../../releases/tag/v0.2.0) for now, because
1.0.0 could not be tested there yet

### First launch (unsigned builds)

| OS | What you may see | What to do |
|----|------------------|------------|
| **macOS** | "Unidentified developer" | Right-click the app → **Open** → confirm once |
| **Windows** | SmartScreen warning | Click **More info** → **Run anyway** |

---

## Keyboard shortcuts

While reviewing a file:

| Key | Action |
|-----|--------|
| `Enter` | Rename or save to armed folder *(also applies pending video trim)* |
| `Ctrl+F` / `⌘F` | Choose or create a subfolder |
| `Ctrl+D` / `⌘D` | Move to `_deleted/` *(works while typing)* |
| `Delete` | Move to `_deleted/` *(when no name is typed)* |
| `⌘⇧Space` / `Ctrl+Space` | Skip |
| `←` `→` | Previous / next |
| `Ctrl+Z` / `⌘Z` | Undo |
| `Ctrl+M` / `⌘M` | Toggle metadata |
| `Ctrl+B` / `⌘B` | Batch optimize |
| `Ctrl+O` / `⌘O` | Options |
| `?` | Help |
| `[` `]` | Set video trim start / end *(`Alt+[` `Alt+]` from the name field)* |
| `E` | Open the video in the editor *(`Alt+E` from the name field)* |
| `G` | See the whole folder in a grid, and back *(`Alt+G` from the name field)* |
| `1` to `9` | Move to that favorite folder *(outside the name field)* |
| `Esc` | Cancel armed folder / close modal |

The ones that apply to each file are **on screen** while you review, and the bar can be
folded. Home, the grid, the editor and batch optimize have their own: see `?` in the app
or the [keyboard reference](https://alexadiaconitei.github.io/quick-media-organizer/docs/keyboard).

---

## FAQ

**Does Delete erase files forever?**  
No. Files go to `_deleted/` inside your media folder. Review them anytime. The only
thing the app deletes for good is the backups of replaced originals, when you ask for it
in **Options > Storage** and nothing needs them to undo.

**How far does undo reach?**  
Each folder keeps its last 100 actions, also after closing the app. A batch that replaced
originals can be undone if a folder was open when it started; otherwise the originals are
only in the backup folder.

**What does the app write, and where?**  
`_deleted/` and the backups of replaced originals go in your folder. The list of folders,
the history and unexported cuts go in the app's own data.
[The whole list](https://alexadiaconitei.github.io/quick-media-organizer/docs/safety).

**Will organizing change capture dates?**  
No. Renaming and moving never touch the file's contents. Trimmed videos keep their
dates and metadata. Batch conversion
re-encodes the image, so the EXIF block is copied across explicitly — that
works for JPEG, PNG and WebP output. AVIF has nowhere to put it, and the
settings panel says so before you start.

**Videos and Live Photos?**  
Yes. Videos preview in-app and can be trimmed losslessly. Live Photo pairs stay in sync.

**HEIC on Windows?**  
It works, preview included. Showing the photo needs FFmpeg, which the Standard installer includes.

**Videos Windows cannot play, such as HEVC?**  
They play in a light version made with FFmpeg. The original is not touched.

**What happens if the app closes during a batch?**

The app checkpoints every completed file. On the next launch it keeps those
results, removes any incomplete temporary output and resumes the pending files. Cuts you
have not exported are saved as you make them.

**Standard or Lite download?**  
Every release ships both:

| | Size (Windows setup) | FFmpeg |
|---|---|---|
| Standard | ~57 MB | included, nothing to install |
| Lite (`-lite`) | ~5 MB | you install it yourself |

Renaming and organizing work in both. Trimming, editing videos and batch optimizing need
FFmpeg, so on Lite install it once with `winget install Gyan.FFmpeg` (Windows),
`brew install ffmpeg` (macOS) or `apt install ffmpeg` (Linux), then reopen the
app. A bundled copy always wins over one found on your PATH, since it is the
build the app was tested against.

Building locally: `pnpm build` produces the Lite installer, `pnpm build:full`
downloads FFmpeg and produces the Standard one.

FFmpeg is GPL-licensed and stays a separate program, invoked as a subprocess;
this app remains MIT. `FFMPEG-LICENSE.txt` travels with the Standard
installer.

---

### In-app updates on a fork

Nothing in the app points at a fixed repository: the update endpoint is written
at build time from `GITHUB_REPOSITORY` (or the `origin` remote when building
locally), so a fork updates from its own releases.

#### Configure GitHub Actions

Generate the signing key pair once from the repository root:

```bash
pnpm tauri signer generate -w .tauri/qmo.key
```

Keep a secure backup of `.tauri/qmo.key` and its password. Do not share the
private key or commit it to the repository. If you lose it, you cannot publish
updates for users whose installed version trusts that key. The
`.tauri/qmo.key.pub` file is public and safe to share.

On the fork's GitHub page, open **Settings > Secrets and variables > Actions >
Secrets**. Select **New repository secret** and create these three repository
secrets:

| Secret | Value |
|---|---|
| `TAURI_SIGNING_PRIVATE_KEY` | contents of `.tauri/qmo.key` |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | the password you chose |
| `TAURI_SIGNING_PUBLIC_KEY` | contents of `.tauri/qmo.key.pub` |

See [GitHub's documentation on repository
secrets](https://docs.github.com/en/actions/how-tos/write-workflows/choose-what-workflows-do/use-secrets)
if that section is not visible. You need write access to the repository.

The workflow signs the update artifacts, generates `latest.json`, and checks
that it contains Windows before publishing the release. A release
without both signing keys still publishes, but does not include the updater.
Defining only one of the two keys makes the workflow fail instead of publishing
a misconfigured release.

#### Publish a release

1. Set the same version in `package.json`, `src-tauri/Cargo.toml` and
   `src-tauri/tauri.conf.json`, then run `cargo check` inside `src-tauri` so
   `Cargo.lock` follows.
2. Move the entries from `Unreleased` in `CHANGELOG.md` into a
   `## [x.y.z] - YYYY-MM-DD` section. The release notes come from that section,
   so a missing or empty one stops the release.
3. Check both locally:

   ```bash
   pnpm verify:release 1.0.0
   ```

4. Publish it either way:
   - **Tag:** push `v1.0.0`.
   - **Manually:** run the **Release** workflow from the Actions tab, give it
     the version, and tick **Publish as a prerelease** if needed. The workflow
     creates the tag itself.

A prerelease version such as `1.0.1-alpha.1` keeps the base version
(`1.0.1`) in the project files and reuses that CHANGELOG section; the built
application still reports the full version. Prereleases never become the
"latest" release, so they do not reach users of the in-app updater.

#### Test a signed build locally

Tauri does not read these keys from `.env` files. In PowerShell, set the
variables for the current session and build the Standard edition with:

```powershell
$env:TAURI_SIGNING_PRIVATE_KEY = ".tauri/qmo.key"
$env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = Read-Host "Key password"
$env:TAURI_SIGNING_PUBLIC_KEY = (Get-Content -Raw .tauri/qmo.key.pub).Trim()
node scripts/updater-config.mjs
pnpm fetch-ffmpeg
pnpm tauri build --config src-tauri/tauri.bundled-ffmpeg.conf.json --config src-tauri/tauri.updater.conf.json
```

To build the signed Lite edition, skip `pnpm fetch-ffmpeg` and run:

```powershell
pnpm tauri build --config src-tauri/tauri.updater.conf.json
```

The [Tauri updater
documentation](https://v2.tauri.app/plugin/updater/) describes the key format
and the signed artifacts.

---

## Build from source

Requirements: [Node.js](https://nodejs.org/) 22.13+, [Rust](https://rustup.rs/),
[pnpm](https://pnpm.io/) (`corepack enable`)

<!-- clone:start -->
Clone and run it locally:

```bash
git clone https://github.com/AlexAdiaconitei/quick-media-organizer.git
cd quick-media-organizer
pnpm install
pnpm dev
```
<!-- clone:end -->

| Command | What it does |
|---|---|
| `pnpm dev` | Runs the desktop app (Tauri + Vite) |
| `pnpm dev:web` | Frontend only, in a browser — no IPC, most actions are inert |
| `pnpm check` | Svelte and TypeScript check |
| `pnpm build` | Lite installer, without FFmpeg |
| `pnpm build:full` | Downloads FFmpeg and builds the standard installer |
| `pnpm fetch-ffmpeg` | Only fetches FFmpeg into `src-tauri/binaries` |
| `pnpm test:e2e` | Builds the app and drives the real window (Windows only, needs FFmpeg) |
| `pnpm fixtures` | Generates a synthetic album in a temporary folder; `--long` adds a 2-hour video |
| `cargo test` (in `src-tauri`) | Rust tests; the FFmpeg ones skip themselves if it is missing |

Two variables let several copies run at once without touching the installed app:

| Variable | Effect |
|---|---|
| `QMO_DATA_DIR` | Settings, logs, caches and, on Windows, the WebView2 profile go to this folder |
| `QMO_DEV_PORT` | Port of the development server for `pnpm dev` (1420 by default) |

---

## Contributors

Everyone whose commits are in this repository, newest release included. The
list is rebuilt by [a workflow](.github/workflows/readme.yml), so merging a pull
request is all it takes to appear here.

<!-- contributors:start -->
<a href="https://github.com/AlexAdiaconitei" title="AlexAdiaconitei"><img src="https://avatars.githubusercontent.com/u/37024953?v=4&s=112" width="56" height="56" alt="AlexAdiaconitei" /></a>
<a href="https://github.com/ferran-zoundroom" title="ferran-zoundroom"><img src="https://avatars.githubusercontent.com/u/265328517?v=4&s=112" width="56" height="56" alt="ferran-zoundroom" /></a>
<!-- contributors:end -->

Pull requests are welcome. See the [contributor graph](../../graphs/contributors)
for the full history, and [open issues](../../issues) for somewhere to start.

---

## Support & contact

This is a personal passion project born from a real need. If you find it useful:

- ☕ **[Buy me a coffee](https://buymeacoffee.com/ferran_vidal)** — helps me maintain and improve it
- ✉️ **Email:** [ferranvidaldev@gmail.com](mailto:ferranvidaldev@gmail.com)
- 💼 **LinkedIn:** [ferran-vidal-belles](https://www.linkedin.com/in/ferran-vidal-belles/)

Issues and PRs welcome on GitHub. I can't promise instant support, but I read everything.

---

## License

MIT — see [LICENSE](LICENSE).

**Author:** [Ferran Vidal Bellés](https://github.com/FerranVidalBelles)

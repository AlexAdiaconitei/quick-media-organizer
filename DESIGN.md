# Design: Quick Media Organizer

How the app looks, moves and speaks, and why. Read it before adding or changing
a screen. The values live in `src/app.css`: this file says what they are for.
When the two disagree, fix one of them on purpose.

## Principles

1. **The photo is the interface.** Greys around it have no hue that competes
   with it, and nothing is drawn over it unless it is about it.
2. **The keyboard goes first, the mouse is never second class.** Every action
   has a key and a button, and the button says its key.
3. **The same thing looks the same everywhere.** One height for controls, one
   shape for buttons, one way of folding, one way of choosing among a few.
4. **One filled button per screen.** It is what Enter does. Everything else is
   quieter.
5. **Say what will happen before it happens.** Where the file will go, which
   characters will be left out, what a conversion would save.
6. **Nothing is lost by accident.** What can be undone does not ask. What cannot
   be undone asks, and the safe answer has the focus.
7. **Show what is needed now.** The rest is one fold away, never missing.
8. **Motion explains.** If it does not say where something comes from or that it
   was done, it is not there.

## System

- Genre: modern-minimal. Shape: app screen. Dark only: photos are judged better
  on it, and the app has no light mode.
- Colour: neutral greys and a warm white. Hue is reserved for meaning.
- Type: the font of the system, five sizes, two weights (400 and 600).
- Smallest window: 900 × 600. Default: 1200 × 800. Both have to work in English
  and in Spanish.

## Tokens

### Colour

| Token | Use |
|---|---|
| `--bg` | The window. Also in `src/app.html` and `src-tauri/tauri.conf.json`, for the first frame |
| `--bg-elevated` | Side panels, dialogs, the timeline |
| `--surface` | Quiet buttons, menus, blocks inside a panel |
| `--surface-hover` | The one above when pointed at, pressed or open |
| `--preview-bg` | Behind photos and videos |
| `--border` | Between areas |
| `--border-strong` | The edge of what floats |
| `--control-line` | The edge of fields, switches and radios. Enough contrast to be found by it alone |
| `--text`, `--muted` | What is read, and what goes with it |
| `--accent`, `--accent-strong` | Chosen, on, primary. `--ink` is written on them |
| `--focus` | The ring of the keyboard |
| `--danger`, `--warning`, `--success` | Only for what they mean, never on their own: an icon or a text says it too |
| `--veil`, `--scrim` | Over a picture, and behind a dialog |

No colour is written outside `:root`. The start screen has its own few in
`app.html`, because it is on screen before the stylesheet.

### Size

| | Values |
|---|---|
| Text | `--size-xs` 12 (figures, keys), `--size-sm` 13 (help), `--size-md` 14 (everything), `--size-lg` 16 (dialog titles, the name field), `--size-xl` 22 (screen titles) |
| Controls | `--control-h` 36, `--control-h-sm` 30. The name field is 44: it is what the app is about |
| Radius | `--radius-sm` 6 (inside something), `--radius` 8 (controls), `--radius-lg` 12 (dialogs, menus) |
| Space | Steps of 4. Below 8, also 2 and 6 |
| Header | `--header-h` 52 |
| Side panel | `--panel-w` 340, and 300 in windows up to 1100 wide |

Figures that change or line up use `font-variant-numeric: tabular-nums`.

### Motion

| Token | Use |
|---|---|
| `--fast` 120 ms | Colour and pressing |
| `--move` 200 ms | Something arrives or changes place |
| `--out` | Arriving |
| `--spring` | The piece that slides under what is chosen |

Only `transform`, `translate`, `scale`, `opacity`, `filter` and colours move. Never width, height
or position: a progress bar grows with `scaleX`. Under `prefers-reduced-motion`
everything ends at once.

## Controls

| | Class or component | When |
|---|---|---|
| Primary | `.primary-btn` | What Enter does. One per screen |
| Quiet | `.ghost-btn` | Any other action |
| Danger | `.danger-btn` | Cannot be undone, or replaces originals |
| Icon | `.icon-btn` | Known by its icon, or repeated many times |
| Small | `.small`, with any of them | In a row of a list, or many together |
| A few options | `Segmented.svelte` | Two or three with short names |
| Many options | `Select.svelte` | Four or more, or with long names |
| On or off | `Switch.svelte` | It applies at once |
| Fold | `.fold` | A title that opens what is under it |
| Search | `.search-field` | A field with its magnifier |
| Nothing here | `EmptyState.svelte` | Icon, what happens, and what to do about it |
| A key | `Kbd.svelte`, `kbd` | Next to what it does |

Every control has its states: at rest, pointed at, pressed (`scale(0.97)`),
focused, chosen and disabled. Disabled is told by fill, ink and cursor, never by
opacity alone. The focus ring is one rule in `app.css`; do not write another.

## Icons

- [Tabler Icons](https://tabler.io/icons), outline, stroke 1.75. Only the ones in
  use are in `src/lib/components/icons.ts`, and `Icon.svelte` draws them.
- 18 px in a button, 16 in a small one, 20 to 40 when they head something.
- They are always decoration for a screen reader. The name is in the text of the
  button, or in its `aria-label`.
- A button with only an icon has `aria-label` and a `title` with the same name
  and its key: `Grid (G)`.
- One icon, one meaning: `optimize` is optimize everywhere, `cut` is the video
  editor, `folderMove` is moving. A filled star is a favourite.
- No emoji and no typed glyphs (`×`, `←`, `★`) as icons.

## Screens

- **Header.** Where you are on the left, the view in the middle, how it is going
  and the tools on the right. Tools are icons in the same order on every screen.
  Optimize also says its name if there is room.
- **Home.** A list and not cards: names, paths and progress are compared by
  reading down. "Open folder" is the primary.
- **Review.** The photo, and a panel in the order of the work: name, where to,
  save; then skip, delete, undo; then trimming, details and shortcuts. With the
  panel below, the first three go in one row.
- **Player.** `VideoControls.svelte`, under the picture and never over it, except in
  full screen, where it goes away when the pointer is still. Its keys work with the
  focus on the video. In full screen no key reaches the file.
- **Grid.** What it shows above, where files can go on the left, what to do with
  the selection below. In a narrow window the actions keep only their icon.
- **Video editor.** Picture, list and timeline. Its tools are icons, grouped:
  play and sound, mark, history, view.
- **Sound.** `VolumeControl.svelte` in the player and in the editor. The option says
  how videos start; these say how they go on, and never change the option. What is
  heard in the editor is not what is exported: that is asked in the export dialog.
- **Batch.** Files on the left, settings on the right, and what it would save next
  to the button that starts it. Profiles first; fine tuning is under "More
  options". Replacing the originals is always in sight, and in red.
- **Dialogs.** The title says what it does. Buttons at the end, the one that does
  it the last. In a long one (`.long`) they stay at the bottom while it scrolls.

## Feedback

| What | Where |
|---|---|
| Something was done | A notice over the picture. It goes away by itself |
| Something failed | A line at the bottom. It stays until it is closed, and the window makes room for it |
| A job | The ring in the header, its panel and the batch screen |
| Files being moved | A dialog with its progress and a way out |
| A field | A line under it, while typing |

## Interaction ideas

The ones that are in, and what each is for:

| Idea | Where | What it says |
|---|---|---|
| Undo Rewind | Review | The photo comes back from the side it left by: up if it was saved, down if it was deleted |
| Rubber Band | Review | There is nothing before the first one |
| Fluid Tab Morph | `Segmented.svelte`, tabs | What was chosen, and what is now |
| Predictive Input | Folder picker | What Tab will complete, in grey after what is typed |
| Inline Validation | Name | Which characters will be left out |
| Checkmark Draw | End of a folder, export | It is finished |
| Crossfade Icons with Blur | Play, stop, sound | The same button, now the other way |
| Progressive Disclosure | Batch, trimming, details, help | There is more if you need it |
| Visible System Status | Header, jobs, folders | How much is left |
| Magnetic Grid | Timeline | Edges stick to the playhead and to clean cuts |
| Peak-End | End of a folder | What you have done, in figures |

Tried and left out: a photo that grows from its tile in the grid to the review
(Shared Element Travel). When the view changes the full photo has not loaded, so
what travels is not what arrives.

Rejected, because they decorate or get in the way of a tool used thousands of
times in a row: glass and refraction, particles, cursor attraction, radial menus,
kinetic type, parallax.

## Words

- Short, and in the words of the user: "folder", "photo", "clip". Sentence case.
- A button is a verb: "Rename", "Optimize 12 files". The same action has the same
  name on every screen.
- An error says what happened, what became of the files and what to do.
- No capitals to shout and no wide letter spacing.
- Every text is in English and Spanish in `src/lib/i18n`. Spanish runs longer:
  check it at 900 × 600.

## Accessibility

- Text has a contrast of 4.5:1, and what is told only by its edge, 3:1.
- Anything that can be pressed is at least 24 × 24.
- Every stop of the Tab key shows the ring. A dialog keeps the focus and gives it
  back.
- Shortcuts with one letter do nothing while a name is being typed.
- Text that is cut with an ellipsis has the whole of it in its `title`.
- `e2e/look.mjs` checks most of this, on the real app, in both languages and in
  two sizes. Call `app.capture` in the test of any new screen.

## Exports

`src/app.css` is the source. What is shared is in `src/lib/styles`; what belongs
to one component, in the component.

# Novelist

A desktop novel-writing app built in Rust with [egui](https://github.com/emilk/egui)/eframe. Organize your book as an outline of sections, keep character and world notes beside the editor, and write in a distraction-free manuscript view.

## Features

- **Outline editor** — sections arranged in a tree with drag-and-drop rearrangement, collapse/expand, and chapter numbering.
- **Manuscript & section views** — write one section at a time or the whole manuscript continuously.
- **Characters & Background** — side views for character sheets (with portraits) and world entries, each searchable from the manuscript via mentions.
- **Spellcheck** — offline dictionary with character/world names automatically recognized, right-click suggestions, ignore-for-session, add-to-dictionary, and smart handling of possessives (`Ragman's`, `Ragmans'`).
- **Find & Replace** — book-wide search with match highlighting and section jumping.
- **Import & Export** — import Markdown or plain text into an outline; export the book back to Markdown or plain text.
- **Audio Setup** — a fourth tab beside Editor, Characters and Background for the narrator voice, narration mode (one narrator performing everyone via audio tags, or a full cast), stability (Creative / Natural / Robust) and the cast. Every character gets a card with name, description, voice direction and a searchable voice picker with ▶ sample playback; add new characters from the same page. The connection status, an **Audio service…** button and **? Help** sit at the top. Help is a live checklist of the whole workflow (connect, narration, voices, review, optional export, generate) that shows each step's progress and has a button to jump to it.
- **Audio service (Settings)** — choose ElevenLabs, get and save a restricted API key (kept in your config folder, not the book file, or read from `ELEVENLABS_API_KEY`), and check it. The built-in guide lists the only permissions Novelist needs.
- **Audio view** — a third editor tab beside Section and Manuscript that shows each section as it will be spoken. Dialogue is attributed automatically (speech verbs, action beats, then back-and-forth); guesses are highlighted with a one-click ✔ Confirm, Next/Previous steps through them book-wide, and a dropdown fixes any line's speaker. **Generate audio** sends a section (or **Generate all…**) to ElevenLabs Text to Dialogue after showing the character/credit cost, saves one MP3 per section in a `<book> audio` folder beside the book, plays it in the app, and marks it out of date when the text, speakers, voices or stability change. Export still writes a review script plus the raw request files.
- **Settings** — font size, manuscript layout (double-spaced, first-line indent), theme, synopsis display, and the audio service.
- **Native macOS menus** — File, Edit, and Settings… (⌘,) live in the Apple menu bar; in-window menus on other platforms.

## Build & Run

Requires a recent stable [Rust toolchain](https://rustup.rs/).

```sh
cargo run        # build and launch
cargo test       # run the test suite
```

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| ⌘/Ctrl+N | New book |
| ⌘/Ctrl+O | Open |
| ⌘/Ctrl+S | Save |
| ⇧⌘/Ctrl+S | Save As |
| ⌘/Ctrl+Z | Undo outline change |
| ⌘/Ctrl+F | Find |
| ⌘/Ctrl+R | Find & Replace |
| ⌘/Ctrl+B / I / U | Bold / Italic / Underline |
| ⌘, (macOS) | Settings |
| Shift+Enter / Enter | Previous / next find match |

## Project layout

```
src/
  app.rs         application shell, menus, panels, windows
  audio.rs       dialogue attribution and ElevenLabs audio-script export
  elevenlabs.rs  API key storage, voice list, sample playback, audio generation
  editor.rs      manuscript editor widget and formatting commands
  model.rs       book/document data model
  format.rs      markdown/inline format parsing and serialization
  import.rs      markdown/plain-text outline import
  search.rs      find/replace and mention detection
  spell.rs       dictionary spellcheck, possessive handling
  portrait.rs    character portrait loading/scaling
  macos_menu.rs  native macOS menu bar (muda, macOS only)
  recents.rs     recently opened books for the launcher
  templates.rs   starter document templates
assets/
  en_US.dic/aff  spellcheck dictionary
  fonts/         bundled UI and manuscript fonts
```

Files are saved in the app's own text-based book format (`.novel` by convention) via `save`/`load` in `model.rs`.

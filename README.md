# Wordmill

A desktop novel-writing app built in Rust with [egui](https://github.com/emilk/egui)/eframe. Organize your book as an outline of sections, keep character and world notes beside the editor, and write in a distraction-free manuscript view.

## Features

- **Edit and Format tabs** — Edit is where you write, one section at a time. Format shows the book the way readers will see it.
- **Icon rail** — on the left of the Edit tab: Text, Characters, Background and Audio setup. Each icon's name appears after the pointer rests on it for three seconds.
- **Outline editor** — sections arranged in a tree with drag-and-drop rearrangement, collapse/expand, and chapter numbering, all in one sans-serif font.
- **Front matter** — Cover, Title page and Copyright are pinned above the outline in every book. They can't be moved or deleted, and their words aren't counted. Cover takes a JPG or PNG (chosen or dropped). Title page holds title, subtitle, author and publisher. Copyright offers All rights reserved, Creative Commons, Public domain or custom text, and fills in the year, author, ISBN and edition.
- **Format tab** — a page-by-page preview of the ebook on a phone, e-reader or tablet at small, medium or large text, with a collapsible column of page thumbnails. The cover, title page and copyright each get their own screen, every part and chapter starts on a new screen, and lone first or last lines are avoided. A Book style panel sets the body font, chapter heading (number and title, title only, number only), heading alignment, scene-break symbol, first-paragraph style and justification; these are saved with the book for EPUB export. Double-click a page to edit it.
- **Word and page counts** — the status bar shows your words and an estimated page count (250 words a page), both excluding the front matter. The Format toolbar shows how many screens the book fills on the chosen device.
- **Characters & Background** — side views for character sheets (with portraits) and world entries, each searchable from the manuscript via mentions.
- **Spellcheck** — offline dictionary with character/world names automatically recognized, right-click suggestions, ignore-for-session, add-to-dictionary, and smart handling of possessives (`Ragman's`, `Ragmans'`).
- **Find & Replace** — book-wide search with match highlighting and section jumping.
- **Import & Export** — open a Word (.docx) or OpenDocument (.odt) manuscript as a new book, with its headings as parts and chapters and its italics, bold and lists kept; import Markdown or plain text into an outline; export the book as an EPUB 3 ebook laid out like the Format tab (cover, title page, copyright, a new screen for each part and chapter, the Book style, and a table of contents), as a Word (.docx) or OpenDocument (.odt) manuscript in standard manuscript format for agents and editors (with optional contact details from Settings on the title page), as a PDF reading copy (Letter or A4) or print-ready interior (5 × 8 to 6 × 9 inches, with mirrored margins, running heads and embedded fonts), or back to Markdown or plain text.
- **Audio setup** — the microphone icon in the rail, with two pages: **Setup** and **Review and generate**. Setup holds the narrator voice, narration mode (one narrator performing everyone via audio tags, or a full cast), stability (Creative / Natural / Robust), **Pronunciation and emphasis** rules and the cast. Rules (Find → Say as, with whole-word and match-case options) respell names or add emphasis or tags wherever a phrase appears, in all automatically spoken text. Every character gets a card with name, description, voice direction and a searchable voice picker with ▶ sample playback; add new characters from the same page. The connection status, an **Audio service…** button and **? Help** sit at the top. Help is a live checklist of the whole workflow (connect, narration, voices, review, optional export, generate) that shows each step's progress and has a button to jump to it.
- **Audio service (Settings)** — choose ElevenLabs, get and save a restricted API key (kept in your config folder, not the book file, or read from `ELEVENLABS_API_KEY`), and check it. The built-in guide lists the only permissions Wordmill needs.
- **Review and generate** — shows each section as it will be spoken. Dialogue is attributed automatically (speech verbs, action beats, then back-and-forth); guesses are highlighted with a one-click ✔ Confirm, Next/Previous steps through them book-wide, and a dropdown fixes any line's speaker. **Generate audio** sends a section (or **Generate all…**) to ElevenLabs Text to Dialogue after showing the character/credit cost, saves one MP3 per section in a `<book> audio` folder beside the book, plays it in the app, and marks it out of date when the text, speakers, voices or stability change. Export still writes a review script plus the raw request files.
- **Audio text** — the audiobook can say things differently from the printed book, and it's all saved in the one `.novel` file. Hover a paragraph in Review and choose **Edit for audio** to write how it should be performed: audio tags like `[whispers]`, "quotes" or CAPS for emphasis, extra punctuation for beats. Speakers still come from the printed text; if the dialogue in your version doesn't line up with the printed paragraph, the narrator reads all of it and Review says so. If you later edit the printed paragraph, its audio version is kept but marked out of date (with the old text, and **Keep audio version**, **Edit** or **Discard**) and counts as something to review; audio versions of deleted paragraphs are listed at the end of the section. **Section audio**, under each section's heading, sets a spoken title and narrator lines before and after the section (e.g. `[long pause]`).
- **Autosave** — a book with a file saves itself 10 seconds after a change, when you switch to another app, and before quitting or opening another book. Writes go through a temporary file, so a crash mid-save can't damage the book. Untitled books wait for Save.
- **File format** — `.novel` files record their format version. A book saved by a newer Wordmill opens with a warning, and saving asks for a new file so nothing the older app doesn't understand is lost.
- **History** — the clock icon in the rail. Save a named version of the book at any time; Wordmill also keeps the book as it was before the first save of each day (the newest 30 of those). Versions are complete `.novel` files in a `<book> versions` folder next to the book. Pick one to compare it with the book now, section by section with word-level changes, then restore a section, put back a removed one, restore the whole version, or open it as a copy.
- **Settings** — editor font size, manuscript layout (double-spaced, first-line indent), theme, and the audio service.
- **Native macOS menus** — File, Edit, and Settings… (⌘,) live in the Apple menu bar; in-window menus on other platforms.

## Build & Run

Requires a recent stable [Rust toolchain](https://rustup.rs/).

```sh
cargo run        # build and launch
cargo test       # run the test suite
```

### Website screenshots

```sh
cargo run --release -- --screenshots ../../Projects/LaravelRust/example-app/public/images/features
```

Opens a sample book (adapted from the windmill chapter of *Don Quixote*, Ormsby's public-domain translation), steps through the Edit, Format, Copyright, Characters, Background, spelling menu and Audio review screens at 1280×820 in light mode, saves one PNG per screen into the folder, and quits. It doesn't touch your settings, recent files or ElevenLabs account. The sample is in `src/shots.rs`. Images are saved at the display's pixel density, so they come out at 2× on a Retina screen.

## Releases

The version lives in `Cargo.toml` and is shown in About Wordmill, Settings and the start screen. Changes are recorded in [CHANGELOG.md](CHANGELOG.md) under `## [Unreleased]` as they land.

To release:

1. On a branch, change `version` in `Cargo.toml`, rename `## [Unreleased]` in `CHANGELOG.md` to `## [x.y.z] - YYYY-MM-DD`, add a fresh `## [Unreleased]` above it, and update the links at the bottom. `cargo test` checks the changelog has the new section.
2. Merge that to `main`, then tag it:
   ```sh
   git switch main && git pull
   git tag v0.3.0 && git push origin v0.3.0
   ```
3. The Release workflow checks the tag matches `Cargo.toml`, runs the tests, builds a universal `Wordmill.app`, and opens a **draft** GitHub release with the changelog notes, `Wordmill-x.y.z-macos.zip`, and the same zip as `Wordmill-macos.zip`. Check the draft, then publish it. Publishing makes it the latest release, which is what https://wordmill.app downloads (`releases/latest/download/Wordmill-macos.zip`).

`scripts/package-macos.sh` builds the same zip locally into `dist/`. The app isn't code-signed yet, so the first launch needs right-click → Open.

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
  model.rs       book/document data model, front matter and book style
  pages.rs       ebook pagination and page drawing for the Format tab
  manuscript.rs  the book as headings, paragraphs and breaks, shared by the exports
  epub.rs        EPUB 3 export, laid out like the Format tab
  docx.rs        Word export in standard manuscript format
  doc_import.rs  shared Word/ODT import: paragraphs and headings to an outline
  docx_import.rs Word import
  odt_import.rs  OpenDocument (LibreOffice) import
  odt.rs         OpenDocument (LibreOffice) export in the same format
  pdf.rs         PDF export: reading copies and print trim sizes
  fonts.rs       the book typefaces, shared by the Format tab and PDF
  contact.rs     the writer's contact details for manuscript title pages
  icons.rs       line icons for the rail and outline, drawn with the painter
  format.rs      markdown/inline format parsing and serialization
  import.rs      markdown/plain-text outline import
  autosave.rs    when to save automatically, and crash-safe writes
  versions.rs    saved versions: storage, automatic versions, compare and restore
  shots.rs       website screenshot mode and its sample book
  search.rs      find/replace and mention detection
  spell.rs       dictionary spellcheck, possessive handling
  portrait.rs    portrait and cover image loading/scaling
  macos_menu.rs  native macOS menu bar (muda, macOS only)
  recents.rs     recently opened books for the launcher
  templates.rs   starter document templates
assets/
  en_US.dic/aff  spellcheck dictionary
  fonts/         bundled UI and manuscript fonts
```

Files are saved in the app's own text-based book format (`.novel` by convention) via `save`/`load` in `model.rs`.

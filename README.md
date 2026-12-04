# Wordmill

A desktop novel-writing app built in Rust with [egui](https://github.com/emilk/egui)/eframe. Organize your book as an outline of sections, keep character and world notes beside the editor, and write in a distraction-free manuscript view.

## Features

Grouped by where they live in the app. Each release's details are in [CHANGELOG.md](CHANGELOG.md).

### Writing

- **Outline** — parts, chapters and scenes in a tree. Drag to rearrange, collapse what you aren't working on, and let chapter numbers follow. Mark sections as Chapter, Part, Front matter or Back matter; only chapters are numbered.
- **Editor** — one section at a time, with bold, italic, underline, headings and lists. Manuscript layout (double-spaced, first-line indent) is optional.
- **Front matter** — Cover, Title page and Copyright are pinned above every outline and aren't counted as words. The copyright page offers All rights reserved, Creative Commons, Public domain or your own text, and fills in the year, author, ISBN and edition.
- **Spelling** — an offline dictionary that already knows your character and place names, with right-click suggestions, ignore, add to dictionary, and possessives (`Ragman's`, `Ragmans'`).
- **Grammar** — offline grammar and punctuation checking with [Harper](https://writewithharper.com), underlined in blue. Right-click for fixes, ignore an issue, or turn a check off. Tuned for fiction: style advice and checks that trip over dialogue are left out, and names are never flagged.
- **Section status** — mark a section Draft, Revised or Done from its right-click menu or above its text. A small coloured dot shows it in the outline, and **Show:** at the top of the outline fades every section that isn’t that status.
- **Point of view** — choose whose point of view a section is told from, from your Characters, beside its status or in its right-click menu. **Show:** filters the outline by POV too.
- **Labels** — words of your own for sections, such as “flashback” or “battle”, ticked or added from “add labels” above the text or **Labels** in the right-click menu. **Show:** filters the outline by label too.
- **Story bible** — facts on characters and Background entries (“eyes: grey”), **who’s here** to mark who is in a section even when unnamed, an **Appears in** list on each entry, and an **Appearances map** of everyone across the book that shows where someone goes missing.
- **Story checks** — Edit → Check story… finds names spelled differently (“Sanco” for “Sancho”) and text that contradicts your facts (“blue eyes” when they’re grey). Each can be shown, fixed or marked not a mistake.
- **Inline notes** — notes to yourself in the text, `[[like this]]`, from **Note** in the format bar or ⇧⌘N. They never print or export, aren’t counted as words or spell-checked, and the status bar lists them to jump to.
- **Cards** — every section as an index card with its title, synopsis, POV, labels and words, grouped under its parts and striped by status or POV. Drag cards to reorder, double-click to open. Filters fade what doesn’t match rather than hiding it, here and in the outline.
- **Plotlines** — name your story’s threads and mark which sections move each one forward. The **Plot** tab shows them as a grid, sections down the side and plotlines across, with a short note in each cell. Coloured bars in the outline and stripes on cards show them too, and **Show:** filters by plotline.
- **Focus mode** — the current section alone, full screen, with its title and synopsis pinned at the top: no outline, rail, toolbars or status bar. ⇧⌘F or View → Focus mode goes in and out, and Esc also leaves.
- **Book length target** — optional. Click the word count in the status bar to set one, and it shows how far along the book is (“42,000 words · 52% of 80,000”). Off until you set it, with no streaks or nagging.
- **Target date** — optional, once a target is set. Pick a date from the calendar and Wordmill estimates a daily pace (“about 670 words a day would reach 80,000 by Mar 31”). It's a guide, not a quota.
- **Writing log** — optional, in the same place. It notes the words you add and remove each day, so revision days count too, and shows only the days you worked: no streaks, no gaps, no reminders.
- **Writing sprints** — in the same panel, pick 10 to 60 minutes and start. A quiet countdown sits in the status bar (or a faint corner in focus mode), and the end is celebrated with confetti and the words written during the sprint.
- **Find & Replace** — book-wide, with highlighted matches and a jump to each section.
- **Counts** — words and estimated pages (250 words a page) in the status bar, leaving out the front matter.

### Story notes

- **Characters** — sheets with portraits, other names, role, facts, description, synopsis and notes. Search the manuscript for every mention.
- **Background** — world entries (places, timeline, research…) by category, with other names and facts, searchable the same way.

### Formatting

- **Format tab** — the book as an ebook on a phone, e-reader or tablet at three text sizes, with page thumbnails. Every part and chapter starts a new screen and lone first or last lines are avoided. Double-click a page to edit it.
- **Book style** — body font (Crimson Text or Noto Sans), chapter heading, alignment, scene-break symbol, first-paragraph style and justification. Saved with the book and used by the EPUB and PDF.

### Import & Export

- **Import** — open a Word (.docx) or OpenDocument (.odt) manuscript as a new book: headings become parts and chapters, and italics, bold, lists and scene breaks come with it. Outlines, characters and background notes can also be pasted or loaded from Markdown or plain text.
- **EPUB** — an EPUB 3 ebook laid out like the Format tab, with a table of contents.
- **PDF** — a reading copy at Letter or A4, or a print-ready interior at 5 × 8 to 6 × 9 inches with mirrored margins, running heads, page numbers, optional right-hand chapter openings, bookmarks and embedded fonts.
- **Manuscripts** — Word and OpenDocument files in standard manuscript format for agents and editors, with optional contact details on the title page.
- **Markdown and plain text** — export the whole book as either.

### Audio (with an ElevenLabs account)

- **Setup** — one narrator performing everyone, or a full cast; voices picked from a searchable list with samples; stability; pronunciation and emphasis rules; and a Help checklist that tracks each step.
- **Review and generate** — each section as it will be spoken, with dialogue attributed automatically and guesses to confirm. Generate a section or the whole book after seeing the cost; one MP3 per section is saved beside the book and marked out of date when anything it depends on changes.
- **Audio text** — rewrite a paragraph just for the recording (audio tags, emphasis, pauses), and add spoken titles and lines before or after a section. Rewrites of edited paragraphs are flagged for review.
- **Audio service** — a restricted API key, kept in your config folder (not the book) or read from `ELEVENLABS_API_KEY`.

### Files

- **Autosave** — a saved book saves itself 10 seconds after a change, when you switch apps, and before quitting or opening another book, writing through a temporary file so a crash can't damage it.
- **History** — save named versions, plus an automatic one before the first save of each day (the newest 30). Compare any version with the book now, section by section, and restore a section, the whole version, or open it as a copy.
- **File format** — `.novel` files record their format version. A book from a newer Wordmill opens with a warning, and saving asks for a new file so nothing is lost.

### The app

- **Layout** — Edit and Format tabs; an icon rail on the left of Edit for Text, Characters, Background, Audio and History.
- **Look** — warm paper panels, a white page and rust highlights, matching wordmill.app, with a warm charcoal dark mode. Choose light, dark or the system setting in Settings → Appearance.
- **Settings** — topics on the left (Editor, Grammar, Appearance, Manuscripts, Export, Audio service) with a search box, and each topic's settings on the right. Everything saves as soon as it changes and is remembered between launches.
- **Menus** — native File, Edit and Settings… (⌘,) menus on macOS; in-window menus elsewhere.
- **Icon** — a windmill wheel; a layered Liquid Glass icon on macOS 26 that follows the system icon style. `scripts/build-icon.sh` redraws it.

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

Opens a sample book (adapted from the windmill chapter of *Don Quixote*, Ormsby's public-domain translation), steps through the Edit, Format, Copyright, Characters, Background, spelling menu, Audio review, History, Settings and focus mode screens at 1280×820 in light mode, saves one PNG per screen into the folder, and quits. It doesn't touch your settings, recent files or ElevenLabs account. The sample is in `src/shots.rs`. Images are saved at the display's pixel density, so they come out at 2× on a Retina screen.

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
| ⇧⌘/Ctrl+N | Note to yourself |
| ⌘, (macOS) | Settings |
| Shift+Enter / Enter | Previous / next find match |

## Project layout

```
src/
  app.rs         application shell, menus, panels, windows
  app/           import & export and Settings parts of the app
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
  settings.rs    preferences remembered between launches
  icons.rs       line icons for the rail and outline, drawn with the painter
  format.rs      markdown/inline format parsing and serialization
  import.rs      markdown/plain-text outline import
  autosave.rs    when to save automatically, and crash-safe writes
  versions.rs    saved versions: storage, automatic versions, compare and restore
  shots.rs       website screenshot mode and its sample book
  search.rs      find/replace and mention detection
  spell.rs       dictionary spellcheck, possessive handling
  story_checks.rs name variants and fact mismatches against the story bible
  portrait.rs    portrait and cover image loading/scaling
  macos_menu.rs  native macOS menu bar (muda, macOS only)
  recents.rs     recently opened books for the launcher
  templates.rs   starter document templates
assets/
  en_US.dic/aff  spellcheck dictionary
  fonts/         bundled UI and manuscript fonts
```

Files are saved in the app's own text-based book format (`.novel` by convention) via `save`/`load` in `model.rs`.

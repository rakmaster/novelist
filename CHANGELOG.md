# Changelog

All notable changes to Wordmill are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and Wordmill uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html). While the version is
0.x, a minor release (0.3.0) may change things that a later 1.0 would treat as
breaking.

The `.novel` book format has its own `format_version`, which changes only when
saved books gain data that older Wordmill versions would lose. It is noted
below when it changes.

## [Unreleased]

## [0.7.1] - 2026-12-04

### Added

- **Plotlines.** Name the threads of your story, such as a quest, a romance or a mystery, and mark which sections move each one forward.
  - **Plot tab**, between Cards and Format: your sections down the side (under their parts) and one column per plotline. Click an empty cell to put the section in that plotline and write a short note about what happens to it there. Click a note to edit it, or right-click to take the section out. Click a section's name to select it, double-click to open it.
  - **+ Plotline** adds a column. Click a column's name to rename it, give it a description, move it left or right, or delete it. Each column shows how many sections it has.
  - Each plotline has its own colour, taken from its place in the list.
  - **Show:** filters the grid the same way as the outline, fading the sections that don't match. The outline's **Show:** menu has a new **Plotlines** group.
  - In the outline, small coloured bars beside a section show its plotlines, and its right-click menu (in the outline and on cards) has **Plotlines**.
  - Above a section's text, a plotline button (shown once the book has plotlines) opens the same menu, and the summary line adds "Plotlines: n".
  - On cards, **Color by → Plotlines** stripes each card with its plotlines' colours.
  - Parts are headings in the grid, so only sections can be in a plotline.

### Changed

- **Book format version 12.** Plotlines and their notes are saved in the book. A book saved by this version and opened in an older Wordmill opens without its file path, so Save there asks for a new file instead of dropping them.

## [0.6.9] - 2026-12-04

### Changed

- **The row above a section's title.** The type comes first, without a number: **Chapter**, **Part**, **Front matter** or **Back matter**, or **Set Type** while Wordmill is only guessing from the title. Status, point of view, labels and who's here are now icon buttons (a flag, an eye, a tag and two people) that open the same menus as before. To their right, one line sums it all up, for example "Chapter - Status: Done - POV: Sancho Panza - Labels: 2 - Here: 3", with **None** for anything not set. Hover it for the label names and who's here. Chapter numbers are still shown in the outline, the Format tab and the exports.
- **Front matter and Back matter.** The old "Front/back matter" type is now two: **Front matter** for a foreword, prelude or prologue, and **Back matter** for an epilogue, afterword or acknowledgements. Neither is numbered. In books from earlier versions, a section set to the old type becomes Front matter if it comes before the first chapter and Back matter if it comes after. Sections whose type is guessed from the title follow the title: an Epilogue, Afterword or Acknowledgements is Back matter. EPUB marks these sections as front matter or back matter.
- **Buttons.** Every button is now a light, see-through amber, like the **Note** button, instead of white. Status and point-of-view buttons above the text take a light wash of their colour when set.
- **Bold, italic and underline buttons** are drawn in the book's serif, so **B** is actually bold.
- **Who's here on cards.** A card's right-click menu now has **Who's here**, the same as the outline's.
- **Book format version 11.** Front matter and back matter are saved separately. A book saved by this version and opened in an older Wordmill opens without its file path, so Save there asks for a new file.
- Tidied the code from the 0.6 releases: the row above the title has its own module, the outline and cards share one set of section menus, and helpers that were no longer used are gone. Added tests that open books saved by each 0.6 release, and a speed check for story checks, notes and word counts on a 120,000-word book.

## [0.6.8] - 2026-12-04

### Added

- **Story checks.** Edit → Check story…, or **Check story…** in the Characters and Background lists, compares the text with the names and facts you've entered and lists where they disagree. Nothing changes unless you choose to, and everything runs on your computer.
  - **Name variants:** a capitalised word one or two letters away from a character's or Background entry's name, such as "Sanco" for "Sancho". **Add as other name** adds it to that entry's other names, for a nickname or a spelling you meant.
  - **Facts:** where a paragraph names one character (or one Background entry) and no other, and says something that contradicts one of its facts. For now that means colours ("her blue eyes" when the fact is "eyes: grey") and ages ("forty years old" when the fact is "age: 50"). Facts with words like "nearly" or "about" aren't checked.
  - **Show** goes to the place in the text, and again to the next one. **Not a mistake** hides a check for good, and **Show them again** at the bottom brings back any you've hidden.
  - Words inside inline notes aren't checked.

### Changed

- **Book format version 10.** Checks you mark as not a mistake are saved in the book. A book saved by this version and opened in an older Wordmill opens without its file path, so Save there asks for a new file instead of dropping them.

## [0.6.7] - 2026-12-04

### Added

- **Facts.** Characters and Background entries have a **Facts** list for short things to keep straight, such as "eyes: grey", "age: 50" or "capital: Varindria". **+ Fact** adds one, and × removes it.
- **Who's here.** Mark the characters and Background entries that are in a section, even where the text doesn't name them, such as a scene where she's only ever "she". Use **who's here** above the text, next to the status, POV and labels, or **Who's here** in the section's right-click menu in the outline.
- **Appears in.** Each character and Background entry lists the sections it's in, in book order, whether the text names it there (with how many times) or you marked it. Click one to go there. This replaces the old Appearances list, which only counted names.
- **Appearances map.** **Appearances map** at the top of the Characters and Background lists shows a grid: a row for each character or entry and a column for each section, in book order. A dot means the text names them there, bigger for more mentions, and a ring means you marked them as there. A faint line runs through five or more sections in a row where someone is missing between appearances, so you can see a character who disappears for a stretch. Hover a dot for the section and the count, and click it to go there.

### Changed

- **Book format version 9.** Facts and who's here are saved in the book. A book saved by this version and opened in an older Wordmill opens without its file path, so Save there asks for a new file instead of dropping them.

## [0.6.6] - 2026-12-04

### Added

- **Inline notes.** Write a note to yourself anywhere in a section's text by putting it in double brackets, `[[like this]]`. **Note** in the format bar, Format → Note to Yourself, or ⇧⌘N wraps the selected words in a note, or adds an empty one at the cursor. Do it again inside a note to turn it back into text. Notes sit on a soft amber highlight in the interface font, so they never look like the book. They never print or export (EPUB, Word, ODT, PDF, Markdown and plain text), aren't read in the audio script, aren't counted as words in any word count, the writing log or sprints, and aren't checked for spelling or grammar. A line holding only a note leaves no empty paragraph behind. Find still searches inside notes.
- **Notes list.** When the book has notes, the status bar shows how many. Click it to list every note under its section, and click a note to go to it.

## [0.6.5] - 2026-12-04

### Added

- **Cards.** A new **Cards** tab beside Edit and Format shows every section as an index card: its number and title, its synopsis, and its point of view, labels and word count along the bottom. A coloured stripe across the top shows its status, or **Color by** POV gives each point-of-view character a colour instead. Sections are grouped under their parts, with each part's chapter and word totals. **Card size** switches between small, medium and large. Click a card to select it, double-click it (or press Enter) to open it in Edit, and drag it to move the section, before or after another card or onto a part's heading. **+ New card** adds a section at the end of that part. A card's right-click menu sets its status, POV and labels. The outline stays beside the cards and follows the same selection.

### Changed

- **Filtering dims instead of hiding.** **Show:** in the outline no longer hides sections that don't match. They stay in place, faded, so you keep the shape of the whole book, and a note under the outline says how many sections match. The Cards tab fades non-matching cards the same way. Sections can now be dragged to new places while a filter is on.

## [0.6.4] - 2026-12-04

### Added

- **Section labels.** Give sections words of your own, such as "flashback", "battle" or "needs research". Use "add labels" above the text, next to the status and POV, or **Labels** in the section's right-click menu in the outline. The menu lists the book's labels as checkboxes, and a field adds a new one. Labels match whatever their case, so "Flashback" and "flashback" are one label, spelled the way you first wrote it. A label disappears from the lists once no section uses it. Hovering a section in the outline shows its labels.
- **Filter by label.** **Show:** at the top of the outline lists every label with the number of sections that have it, after statuses and points of view.

### Changed

- **Book format version 8.** Labels are saved in the book. A book saved by this version and opened in an older Wordmill opens without its file path, so Save there asks for a new file instead of dropping them.

## [0.6.3] - 2026-12-04

### Changed

- **Wordmill's own colours.** The window now uses the same palette as wordmill.app instead of Apple's stock grey and blue. In light mode the panels are warm paper with ink-coloured text, and the page you write on stays white. In dark mode everything is warm charcoal. Selections, the selected outline row, focus and hover outlines, and other highlights are rust instead of blue. The Revised status dot is a muted slate blue to match. Spelling and grammar underlines keep their usual red and blue, and the Format tab's page previews stay white.

## [0.6.2] - 2026-12-04

### Added

- **Point of view.** Choose whose point of view a section is told from, picked from your Characters. Use "set POV" next to the status above the text, or **Point of view** in the section's right-click menu in the outline. Hovering a section in the outline shows its POV.
- **Filter by point of view.** **Show:** at the top of the outline now lists your characters, with the number of sections told from each, as well as statuses. Picking one shows only the sections from that character's point of view.

### Changed

- Deleting a character also clears it as the point of view of any section.
- **Book format version 7.** Point of view is saved in the book. A book saved by this version and opened in an older Wordmill opens without its file path, so Save there asks for a new file instead of dropping it.

## [0.6.1] - 2026-12-04

### Added

- **Section status.** Mark a section Draft, Revised or Done, either from Status in its right-click menu in the outline or with the control beside "change type" above its text. Each status shows as a small coloured dot at the right of the section's row (amber, blue or green), and hovering the row names it. Status is optional, and sections start with none.
- **Outline filter.** **Show:** at the top of the outline narrows it to sections with one status, or with none, and lists how many there are of each. The parts and chapters that contain them stay visible, dimmed, so you can see where they are. Sections can't be dragged while the outline is filtered; choose **Show: All** to rearrange.

### Changed

- **Book format version 6.** Status is saved in the book. A book saved by this version and opened in an older Wordmill opens without its file path, so Save there asks for a new file instead of dropping the statuses.

## [0.5.6] - 2026-12-04

The last 0.5 release: fixes and tidying, no new features.

### Fixed

- Opening another book during a writing sprint no longer counts that book's text as written in the sprint. The sprint simply ends.
- Restoring a version from History during a sprint no longer counts the whole restore as writing. Words written before the restore are kept.
- In focus mode, Esc on the end-of-sprint celebration now only dismisses it, instead of also leaving focus mode.
- The pace estimate includes the year when the target date isn't this year ("by Mar 31, 2027").

### Changed

- Tests now cover opening books saved by each 0.5 release, restoring a version mid-sprint, and how dates are written in the goals panel. A new speed check confirms that comparing a 120,000-word book for the log and sprints takes about a quarter of a millisecond.

## [0.5.5] - 2026-12-04

### Added

- **Writing sprints.** In the goals panel (click the word count in the status bar), choose 10, 15, 25, 45 or 60 minutes and start a sprint. While it runs, a grey "Sprint · 18 min left" sits in the status bar, or faintly in a corner in focus mode. At the end comes a celebration: confetti, a cheer such as "Nicely done!", and the new words in large type ("612 new words in 25 minutes", "and 40 trimmed along the way"), with Done and "Another 25 minutes". A sprint with no new words still gets a kind word. The celebration doesn't block writing, and if the window is in the background, the Dock icon bounces once. You can see the words so far or end the sprint early from the panel. Sprints aren't saved in the book.

## [0.5.4] - 2026-12-04

### Added

- **Target date and pace estimate.** Once a book has a length target, the same panel (click the word count in the status bar) has an optional "Finish by" date, chosen from a small calendar. Wordmill then estimates a daily pace, for example "About 670 words a day would reach 80,000 by Mar 31", rounded and described as a guide, not a quota. It never says how far behind you are. If the date passes, it simply asks for a later one. Removing the target also clears the date.

### Changed

- Setting a target no longer closes the panel, so you can go on to choose a date.
- **Book format version 5.** The date is saved in the book. A book saved by this version and opened in an older Wordmill opens without its file path, so Save there asks for a new file instead of dropping the date.

## [0.5.3] - 2026-12-04

### Added

- **Writing log.** Click the word count in the status bar and tick "Keep a writing log for this book". Wordmill then notes the words you add and remove each day, so a day of revising counts as work too. The log lists only the days you wrote or revised, newest first. It's off until you turn it on, it stays in that panel, and there are no streaks, gaps or reminders. Turning it off stops logging and keeps the days already logged.

### Changed

- **Book format version 4.** The log is saved in the book. A book saved by this version and opened in an older Wordmill opens without its file path, so Save there asks for a new file instead of dropping the log.

## [0.5.2] - 2026-12-04

### Added

- **Book length target.** Click the word count in the status bar to set an optional target for the book. The status bar then shows how far along it is, for example "42,000 words · 52% of 80,000". It's off until you set one, and Remove target in the same place turns it off again. There are no streaks, reminders or "behind" warnings.

### Changed

- **Book format version 3.** The target is saved in the book. A book saved by this version and opened in an older Wordmill opens without its file path, so Save there asks for a new file instead of dropping the target.

## [0.5.1] - 2026-12-04

### Added

- **Focus mode.** Write with only the current section on screen, full screen: no outline, rail, toolbars or status bar. Its title and synopsis stay at the top as a reminder of what the section is for, and the text scrolls beneath them. Turn it on with the Focus button at the right of the formatting toolbar, View → Focus mode or ⇧⌘F, and leave with ⇧⌘F or Esc. Spelling and grammar underlines, their right-click fixes and ⌘B, ⌘I and ⌘U still work. If the window was already full screen it stays that way when you leave.

## [0.4.5] - 2026-12-03

### Changed

- **Rename sections the way you rename files in Finder.** Double-click a section in the outline, or its title above the text, and it becomes a text box with the name selected. Return or clicking away keeps the new name, and Esc keeps the old one. Rename is also in the outline's right-click menu and the title's, Return renames the selected section, and a new section starts with its name ready to type over. Before, the title above the text could be edited, but nothing showed it, and the outline couldn't rename at all.
- Character names in Audio setup → Cast show they can be edited: a faint line under them, a light box on hover and an outline while typing.

## [0.4.4] - 2026-12-03

The 0.4 cleanup release: no new features.

### Changed

- **A smaller download.** The app is built without debug symbols and with whole-program optimisation, and the splash picture is a JPEG instead of a PNG. That more than makes up for the grammar checker added in 0.4.3.
- The README lists grammar checking, the Grammar settings topic and the new icon.

### Fixed

- **Spelling and grammar underlines sit just under their words.** In manuscript layout they were drawn at the bottom of each double-spaced line, nearer the next line than the word they marked.

## [0.4.3] - 2026-12-03

### Added

- **Grammar checking.** Grammar and punctuation problems are underlined in blue as you type: words like “to to” and “a apple”, stray capitals (“HIs”), wrong plurals, doubled spaces and short ellipses. Right-click one to see what's wrong, apply a fix, ignore it for the session, or turn that check off. Character and place names are never flagged. Checking runs on your Mac with [Harper](https://writewithharper.com); nothing is sent anywhere.
- Settings → Grammar turns grammar checking on or off and lists the checks you've turned off, each with a button to turn it back on. Edit → Underline grammar problems also turns it on or off.
- Harper's style advice (“very good” → “excellent”) and the rules that misfire on fiction are left out.

## [0.4.2] - 2026-12-03

### Changed

- **A new app icon: a windmill wheel.** On macOS 26 and later it is a layered Liquid Glass icon that follows your icon style (default, dark, clear or tinted); older macOS shows a flat version of the same artwork.

## [0.4.1] - 2026-12-03

### Changed

- **A new Settings window.** Settings (⌘,) is larger and resizable, with topics down the left (Editor, Appearance, Manuscripts, Export, Audio service) and the chosen topic's settings on the right, each with a line explaining what it does. A search box filters the topics. The window reopens at the same size and on the topic you last used, and the Audio service buttons in Audio setup open straight to their topic.
- Spellcheck can now be turned on or off in Settings → Editor, as well as from the Edit menu.
- The default PDF page size and right-hand chapter openings can be set in Settings → Export, as well as in Export PDF.

## [0.3.8] - 2026-12-03

The 0.3 cleanup release: no new features.

### Fixed

- **Settings are remembered between launches.** Editor font size, Manuscript layout, theme, spellcheck on or off, the Format tab's device, text size and thumbnails, and the PDF page size and right-hand chapter choice used to reset every time Wordmill started. They're now saved in `settings.json` in Wordmill's settings folder, alongside your contact details.
- The Settings window now says the contact details appear on ODT manuscripts as well as Word ones.

### Changed

- The README's feature list is grouped by area of the app (Writing, Story notes, Formatting, Import & Export, Audio, Files, The app).
- Under the hood: the import, export and Settings code added this round moved out of the main app file, every clippy warning is fixed, and a new test opens a book saved by Wordmill 0.2.0 and exports it in every format.

## [0.3.7] - 2026-12-03

### Added

- **Import OpenDocument (.odt) files**, from LibreOffice and other OpenDocument editors. They import the same way as Word documents: headings become parts and chapters (or "Chapter 3" and "Prologue" lines in documents without headings), and italics, bold, underlining, lists, scene breaks and extra spaces are kept. Footnotes, comments, tracked deletions, images and tables of contents are left out. A manuscript exported from Wordmill as ODT comes back with the same outline and text.

### Changed

- File → Import Word document… is now **Import Word or ODT document…**, and the start screen's Import Word… button is now **Import…**. Both accept .docx and .odt files.

## [0.3.6] - 2026-12-03

### Added

- **Import Word documents.** File → Import Word document… (or Import Word… on the start screen) opens a .docx manuscript as a new book. Word's heading styles become parts and chapters, with a top level that has no text of its own read as parts. Lower headings become subheadings in the text. Documents without heading styles are split at lines such as "Chapter 3", "Part Two: The Inn" and "Prologue". Italics, bold, underlining, bulleted and numbered lists, and scene breaks (`#`, `***`, `* * *`) are kept. Text before the first heading goes in a "Front matter" section, so nothing is lost. Deleted tracked changes, comments, footnotes and images are left out. A manuscript exported from Wordmill comes back with the same outline and text.

### Changed

- File → Import… is now **Import outline & notes…**, to tell it apart from Word import. It works as before.

## [0.3.5] - 2026-12-03

### Added

- **Export PDF.** File → Export PDF… (or the button under Book style in the Format tab) saves the book as a PDF laid out with the Book style. Pick a page size:
  - **Letter or A4** for a reading copy to share or print at home: the cover, title page and copyright, then the book, with page numbers.
  - **5 × 8, 5.25 × 8, 5.5 × 8.5 or 6 × 9 inches** for a print-on-demand interior (KDP, IngramSpark and others): wider inside margins that swap sides on left and right pages, the title at the top of right-hand pages, page numbers counted from the first page of text, and no cover. You can choose to start each part and chapter on a right-hand page; blank pages are added where needed.
- The PDF has bookmarks for every part and chapter, and its fonts are embedded, so it looks the same everywhere and print services accept it. Text can be searched and copied.

### Changed

- The Format tab now shows italics in the true italic typefaces, so it matches the PDF. The sans serif style uses Noto Sans. Both fonts are under the SIL Open Font License, which allows embedding them in books you sell.

## [0.3.4] - 2026-12-03

### Added

- **Export ODT manuscript.** File → Export ODT manuscript… saves an OpenDocument text file for LibreOffice, in the same standard manuscript format as the Word export: the title page with your name, contact details from Settings and approximate word count; "Surname / TITLE / page" at the top of every page after it; double-spaced Times New Roman with half-inch indents; each part and chapter on a new page; `#` scene breaks; and END. Chapters show in LibreOffice's Navigator.

## [0.3.3] - 2026-12-03

### Added

- **Export Word manuscript.** File → Export Word manuscript… saves a .docx in standard manuscript format, the layout agents and editors ask for: 12 pt Times New Roman, double-spaced, half-inch paragraph indents and one-inch margins; a title page with your name, an approximate word count ("about 82,000 words") and the title and byline halfway down; "Surname / TITLE / page" at the top of every page after it; each part and chapter starting a third of the way down a new page; `#` for scene breaks; and END after the last line. Italics, bold and underlining are kept. Chapters use Word's heading styles, so they show in Word's navigation pane. The Book style isn't used here; it's for the ebook.
- **Contact details for manuscripts.** Settings → Manuscript title page holds an optional legal name (for pen names), address, phone and email. When filled in, they appear under your name on the Word manuscript's title page; the byline still uses the book's author. They're saved with Wordmill's settings, so every book uses them.

### Fixed

- A line of `***` or `* * *` is now a scene break everywhere, as a lone `#` already was: the Format tab and EPUB draw it in the Book style instead of a blank line. Audio already treated it as one.

## [0.3.2] - 2026-12-03

### Added

- **Export EPUB.** File → Export EPUB… (or the button under Book style in the Format tab) saves the book as an EPUB 3 ebook for Apple Books, Kobo, Google Play Books and Kindle (through Send to Kindle). It follows the Format tab: the cover, title page and copyright each get their own screen, every part and chapter starts a new one, and the Book style sets the font, chapter headings, alignment, scene breaks, first paragraphs and justification. The table of contents lists parts with their chapters.
- The EPUB identifies the book by its ISBN when it has one, so stores and libraries can match it.

### Changed

- Each release also includes the macOS zip as `Wordmill-macos.zip`, so wordmill.app can always link to the latest download.

## [0.3.1] - 2026-12-02

### Added

- **Autosave.** A book that already has a file is saved automatically 10 seconds after it changes, and straight away when you switch to another app. Quitting, opening another book or starting a new one saves it too, instead of asking. Untitled books, and books opened from a newer Wordmill, still wait for Save.
- If an automatic save fails, the status bar says so, your changes stay open, and Wordmill tries again a minute later.

### Changed

- Books are written to a temporary file beside the book and then renamed into place, so a crash or power cut during a save can't leave a half-written book.
- History's automatic daily version still keeps the book as it was before the first save of each day, whether that save was automatic or not.

## [0.2.0] - 2026-12-02

The first tagged release, and the first under the Wordmill name.

### Added

- **Audiobook drafts with ElevenLabs.**
  - Dialogue is attributed to characters automatically, using speech verbs, action beats and the back-and-forth of a conversation. Guesses are highlighted for review, with a one-click Confirm and Next/Previous through the whole book.
  - Narrator voice, one-narrator or full-cast mode, stability, and a card for each character with voice direction and a searchable voice picker with sample playback.
  - Generate one section or the whole book, after seeing the character cost. One MP3 per section is saved beside the book and marked out of date when the text, speakers, voices or settings change.
  - Export a review script and the raw Text to Dialogue request files.
  - A Help checklist that walks through connecting, casting, reviewing and generating.
- **Audio-only text**, for when the audiobook should say something differently from the printed book:
  - Pronunciation and emphasis rules (Find → Say as) for the whole book.
  - Per-section spoken title, and narrator lines before and after a section, such as `[long pause]`.
  - An audio version of any paragraph, with tags, emphasis and punctuation. Editing the printed paragraph keeps its audio version but marks it out of date until you keep, edit or discard it.
- **Edit and Format tabs.** Format previews the ebook on a phone, e-reader or tablet at three text sizes, with page thumbnails, chapters starting on a new screen, and lone first and last lines avoided. A Book style panel sets the body font, chapter headings, scene breaks, first paragraph and justification.
- **Front matter** pinned above every outline: Cover, Title page and Copyright, with copyright templates that fill in the year, holder, ISBN and edition.
- **Icon rail** for Text, Characters, Background, Audio setup and History.
- **Drag cues** in the outline: a grip handle, a ghost of the dragged row, and a drop line at the right indent.
- **Page count** in the status bar, alongside the word count, both leaving out the front matter.
- **History: saved versions of a book.** A clock icon in the rail opens History.
  - **Save version** keeps the book as it is now under a name you choose, including unsaved changes.
  - Before the first save of each day, Wordmill keeps the book as it was on disk as an automatic version. The newest 30 automatic versions are kept; named ones are never deleted automatically.
  - Versions are complete `.novel` files in a `<book> versions` folder beside the book, listed in its `index.json`. Each one opens on its own.
  - **Compare** any version with the book as it is now, section by section: changed, added since, removed since and moved sections, with word-by-word changes and runs of unchanged paragraphs folded away.
  - **Restore this section** (or **Put back** for a removed one), **Restore this version** for the whole book (the current book is saved as a version first, and Undo works), **Open as a copy**, **Rename** and **Delete**.
- **Version shown in the app:** About Wordmill (macOS menu), Settings, and the start screen.
- **Screenshot mode** (`--screenshots <folder>`) that saves the website's feature screenshots from a built-in Don Quixote sample book.

### Changed

- **Renamed from Novelist to Wordmill.** The settings folder moves to `…/Wordmill` on first launch, so your saved ElevenLabs key and recent books carry over. Books keep the `.novel` extension.
- **New start screen** in the website's style: parchment, ink and rust, with the watercolor splash, New book and Open buttons, and recent books.
- New books use the `eleven_v4` ElevenLabs model. Existing books keep the model they were saved with.
- **Book format version 2.** Books now record a `format_version`. A book saved by a newer Wordmill opens without its file path, so Save asks for a new file instead of overwriting it and dropping data this version doesn't understand.

## [0.1.0]

The original app, as Novelist. Not tagged.

### Added

- An outline of parts, chapters and scenes, each holding its own text, with drag-and-drop rearranging, collapsing and automatic chapter numbers.
- A manuscript editor with bold, italic, underline, headings and lists, and an optional manuscript layout.
- Character sheets with portraits, and background notes filed by category, with mentions found in the text.
- An offline spellchecker that knows your character and place names.
- Book-wide find and replace.
- Markdown and plain-text import and export.

[Unreleased]: https://github.com/rakmaster/wordmill/compare/v0.7.1...HEAD
[0.7.1]: https://github.com/rakmaster/wordmill/compare/v0.6.9...v0.7.1
[0.6.9]: https://github.com/rakmaster/wordmill/compare/v0.6.8...v0.6.9
[0.6.8]: https://github.com/rakmaster/wordmill/compare/v0.6.7...v0.6.8
[0.6.7]: https://github.com/rakmaster/wordmill/compare/v0.6.6...v0.6.7
[0.6.6]: https://github.com/rakmaster/wordmill/compare/v0.6.5...v0.6.6
[0.6.5]: https://github.com/rakmaster/wordmill/compare/v0.6.4...v0.6.5
[0.6.4]: https://github.com/rakmaster/wordmill/compare/v0.6.3...v0.6.4
[0.6.3]: https://github.com/rakmaster/wordmill/compare/v0.6.2...v0.6.3
[0.6.2]: https://github.com/rakmaster/wordmill/compare/v0.6.1...v0.6.2
[0.6.1]: https://github.com/rakmaster/wordmill/compare/v0.5.6...v0.6.1
[0.5.6]: https://github.com/rakmaster/wordmill/compare/v0.5.5...v0.5.6
[0.5.5]: https://github.com/rakmaster/wordmill/compare/v0.5.4...v0.5.5
[0.5.4]: https://github.com/rakmaster/wordmill/compare/v0.5.3...v0.5.4
[0.5.3]: https://github.com/rakmaster/wordmill/compare/v0.5.2...v0.5.3
[0.5.2]: https://github.com/rakmaster/wordmill/compare/v0.5.1...v0.5.2
[0.5.1]: https://github.com/rakmaster/wordmill/compare/v0.4.5...v0.5.1
[0.4.5]: https://github.com/rakmaster/wordmill/compare/v0.4.4...v0.4.5
[0.4.4]: https://github.com/rakmaster/wordmill/compare/v0.4.3...v0.4.4
[0.4.3]: https://github.com/rakmaster/wordmill/compare/v0.4.2...v0.4.3
[0.4.2]: https://github.com/rakmaster/wordmill/compare/v0.4.1...v0.4.2
[0.4.1]: https://github.com/rakmaster/wordmill/compare/v0.3.8...v0.4.1
[0.3.8]: https://github.com/rakmaster/wordmill/compare/v0.3.7...v0.3.8
[0.3.7]: https://github.com/rakmaster/wordmill/compare/v0.3.6...v0.3.7
[0.3.6]: https://github.com/rakmaster/wordmill/compare/v0.3.5...v0.3.6
[0.3.5]: https://github.com/rakmaster/wordmill/compare/v0.3.4...v0.3.5
[0.3.4]: https://github.com/rakmaster/wordmill/compare/v0.3.3...v0.3.4
[0.3.3]: https://github.com/rakmaster/wordmill/compare/v0.3.2...v0.3.3
[0.3.2]: https://github.com/rakmaster/wordmill/compare/v0.3.1...v0.3.2
[0.3.1]: https://github.com/rakmaster/wordmill/compare/v0.2.0...v0.3.1
[0.2.0]: https://github.com/rakmaster/wordmill/releases/tag/v0.2.0
[0.1.0]: https://github.com/rakmaster/wordmill/commits/main

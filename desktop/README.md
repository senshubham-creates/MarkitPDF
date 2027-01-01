# MarkitPDF for Windows, macOS and Android (Rust)

MarkitPDF is a desktop app for reading PDFs, highlighting what matters by
priority (P1 to P4), and keeping a note with each highlight. This folder is a
native rewrite of the web app in Rust. It runs on Windows, macOS and Android
with no browser, server or account.

## Download and run

Every push builds the app on GitHub Actions. Open the latest **Desktop app**
run on the repository's Actions tab and download the file for your computer:

| Computer | Download | Then |
| --- | --- | --- |
| Windows 10/11 | `MarkitPDF-windows-x64` | Unzip, then double-click `MarkitPDF.exe`. Keep `pdfium.dll` and the `drawio` and `voice` folders next to it. |
| Mac with Apple silicon (M1 and later) | `MarkitPDF-macos-apple-silicon` | Unzip, then drag `MarkitPDF.app` to Applications. |
| Mac with Intel | `MarkitPDF-macos-intel` | Same as above. |
| Android 9 or later | `MarkitPDF-android` | Unzip, open `MarkitPDF-android.apk` on the phone and allow your browser or file app to install unknown apps. |

The builds are not signed yet. Windows SmartScreen may say "Windows protected
your PC": click **More info**, then **Run anyway**. On a Mac, the first time,
right-click the app and choose **Open** (on macOS 15, open it once, then go to
System Settings, Privacy & Security, and click **Open Anyway**).

## Using it

- **The tool wheel**: all tools live in a round wheel that floats over the
  page, like the brush wheel in a drawing app. There is no toolbar along the
  top.
  - The wheel has two layers. The inner layer is the wheel itself: zoom in
    the middle disc, the tools in the ring, round buttons on the left and a
    strip of quick colours (P1 red, P2 blue, P3 yellow, P4 grey, and your
    last other colour) underneath. The colours were picked to stay apart for
    colour-blind eyes.
  - Tap the rainbow chip at the end of the strip to open the outer colour
    layer: a large disc grows out of the wheel, a dark band of P1 to P4 and
    greys sweeps round it, and colour tiles fly out and settle in columns.
    Drag the tiles (or scroll) to turn the ring and tap a colour to choose it.
    It closes by itself when you pick a colour or anything else on the wheel,
    tap away, or press Esc. Colours outside P1 to P4 carry no priority; notes
    made with them are listed under "Other colours".
  - Tap the coloured middle to fold the wheel to a small reactor-style disc
    (its centre triangle glows in the colour last used; it gives under a
    press, springs open, and trails a little behind the pointer when
    dragged), and tap the disc
    to open it again. Drag the wheel to move it.
  - The ring holds the tools: Highlight (H), Underline (U), Wavy underline
    (W), Pen (P), Text box (T), Sticky note (N) and Eraser (E), plus Cursor
    (V) at the top: select and copy text without marking it (picking a
    highlight tool next marks what you selected). The wheel remembers the
    tool when it folds.
  - **Double-click or right-click** anywhere (or tap with two fingers on a
    trackpad) to bring the wheel to the pointer and open it; do it again to
    fold it. (Not inside the notes panel or while typing.)
  - Round buttons on the right, bottom to top: Undo, Redo, Copy, Paste,
    Screenshot, Merge highlights (dark when on), Export notes, and the menu
    (Open, Save PDF with your marks, Export Markdown, Recent, Merge
    highlights, Show notes panel).
  - Where the wheel is, whether it is open, the tool, the colour, Merge and
    Notes are remembered the next time you open the app.
- **No wheel** (menu → Wheel style): drag across text, or double-click a word,
  and the tools open above it. "My tools" is a bar you customise, with the rest
  behind the up arrow; "All tools" shows every one in a row. Right-click the
  page for the tools that need no text. Code: `src/app/selbar.rs`.
- **Side panel**: a bar on top switches between Contents (sections, page
  pictures, figures), Bookmarks (the PDF's own plus yours; rename, delete,
  search), Notes, and Search (this PDF or all your notes, Ctrl/Cmd+F). Each
  note has a paperclip for links. Code: `src/app/side.rs`. Each part has a
  banner with its own pen drawing: `src/app/banner.rs`, `assets/banners/`.
- **Into a note**: the plus on a note adds pictures from files or what you
  copied; picture files can be dropped on the window, and pictures pasted
  while typing. In the Google panel, "Add to note" shows on pictures and
  selected text, and both can be dragged onto a note (not on Android, where
  you copy and paste). The panel's pages aren't trusted: the app takes only
  messages with its own script's secret key, and only http, https and inline
  pictures up to 25 MB. Code: `src/clip.rs`, `src/clip.js`,
  `src/app/clips.rs`.
- **Sections for any PDF**: when a PDF has no list of sections, they are
  worked out from its larger, bold and numbered lines, on your computer.
  Code: `src/headings.rs`.
- **Two PDFs side by side** (the columns button in the footer, or the menu):
  each scrolls and zooms on its own; press one to work on it. Code:
  `src/app/split.rs`.
- **Sync notes** (the cloud button, or the menu): pick the same Google Drive,
  OneDrive, iCloud Drive or other folder on each computer. Each device writes
  only its own files there; the newest change to each note, mark or bookmark
  wins, and removed ones stay removed. "Copy the PDFs too" is optional.
  Settings and the Notion connection never go there. Not on Android yet.
  Code: `src/sync.rs`, `src/app/syncing.rs`.
- **Arrange pages** (menu, or Contents → Pages): drag to reorder, rotate,
  delete, split into several PDFs, or add another PDF. Saving makes a new file,
  and your notes move with their pages. Code: `src/arrange.rs`,
  `src/app/pages.rs`.
- **Read aloud** with a natural voice that runs on your computer, without the
  internet: five female and five male ones, chosen in the player. Code:
  `src/speech.rs`, `src/natural.rs`, `src/words.rs`.
- **Dark pages** and **flashcards** from your highlights (with Anki export).
  Click a citation like [2] to see its reference. Code: `src/app/extras.rs`.
- **Open a PDF** from the wheel's menu, Ctrl+O (Cmd+O on a Mac), by dropping a
  PDF on the window, or from Recent. On Windows you can also run
  `MarkitPDF.exe path\to\file.pdf`.
- **Highlight, Underline, Wavy**: drag across text and it is marked straight
  away in the wheel's colour. Press 1 to 4 right after to change its priority.
  Highlights have no outline and the text under them stays crisp. Copy still
  copies the text you just marked.
- **Pen**: draw freehand curves; strokes are smoothed.
- **Text box**: click the page and type. Click a box to edit it, drag its edge
  to move it. An empty box disappears.
- **Sticky note**: click the page to drop a note icon; click the icon to open,
  edit or delete it.
- **Eraser**: click or drag over a mark to remove it.
- **Paste** puts copied text into a new text box in the middle of the view
  (Ctrl/Cmd+V does the same).
- **Screenshot**: drag a box over the page. The picture is copied, and it
  becomes a new note with the picture in it; the box stays marked on the page
  in the wheel's colour. To put a screenshot into an existing note instead,
  click the note and press its "Add screenshot" button. You can also paste a
  copied picture (Ctrl/Cmd+V) into the selected note. Right-click a picture to
  save it as a PNG or remove it.
- **Diagrams** (draw.io): click a note, then its diagram button (next to
  the camera) to draw a diagram for that note. [draw.io](https://www.drawio.com)
  opens in a panel beside the notes, with all its shapes, arrows, text and
  styles, and runs offline from files inside the app (nothing is sent over
  the internet). It saves into the note as you draw. **Done** (or draw.io's
  "Save & Exit") closes the panel and puts a picture of the diagram in the
  note; click the picture to edit it again, or right-click it to save it as
  a PNG or remove it. Each note has its own diagram, kept with the note, and
  Markdown export includes the pictures. A diagram left empty is dropped.
  On Windows this uses Microsoft Edge WebView2, which Windows 10 and 11
  already have; on a Mac it uses the system's WebKit.
- **Undo and redo**: the wheel's buttons, Ctrl/Cmd+Z, Ctrl/Cmd+Shift+Z or Ctrl+Y.
- **Save PDF with your marks** (menu) writes a copy of the PDF with
  highlights, underlines, pen strokes and sticky notes as standard PDF
  annotations (they show in Acrobat, Preview and browsers, and notes appear as
  annotation comments) and text boxes as text on the page.
- **Note formatting**: click a note to show its formatting bar: font, size,
  paragraph style (Heading 1 to 3, Subheading), bold, italic, underline,
  highlight, and one List menu for dot (`• `) and dash (`- `) bullets and
  numbered lists (Enter
  carries a list on; Enter on an empty item ends it). Lines are spaced out,
  with extra room around headings. Notes are stored as Markdown-style text
  (`# `, `**bold**`, `*italic*`, `++underline++`, `==highlight==`), so
  Markdown export keeps the formatting.
- **Fonts for notes**: bundled with the app (all SIL Open Font License,
  except Special Elite under Apache 2.0; licences in `assets/fonts`): Noto
  Sans and Serif, Fredericka the Great, Special Elite ("Typewriter"),
  Courier Prime, Playfair Display, Lora, Montserrat, Caveat, Dancing Script,
  Patrick Hand and Comic Neue. Fonts that come with the computer are offered
  too when present, e.g. American Typewriter, Avenir Next, Futura, Didot,
  Baskerville, Marker Felt and Noteworthy on a Mac, Georgia, Calibri,
  Cambria and Garamond on Windows (they are read from the system, not
  bundled).
- **Matte black** is a black, flat interface round white pages. In light mode,
  Glass and Frosted glass come in six colours (menu → Glass colours).
- **Themes** (menu → Theme): **Glass** (the default: clear, see-through
  panels and wheel over a soft colour wash, bright rims), **Frosted glass**
  (milkier panels, a white wheel) and **Classic** (solid panels). Themes live
  in `src/glass.rs`; a new one is a `ThemeName` plus its `Look` (light and
  dark) and `WheelColours`. Mode: Auto / Light / Dark. On a Mac the title bar
  is see-through. The app's own text uses San Francisco on a Mac, Segoe UI
  on Windows and Inter elsewhere. (egui can't blur what's behind the window,
  so the glass is painted rather than live-blurred.)
- **Shōnen Burst** theme: a red-to-yellow sunburst with speed lines, thick
  ink outlines, hard comic shadows and Bangers lettering (OFL, bundled) for
  titles. In dark mode the burst turns to embers and the outlines glow
  yellow. Menu → Background → Picture… puts your own picture behind any
  theme (a copy is kept in the app's folder; "Theme's own" removes it).
- **Wheel hover**: resting the pointer on a tool or colour for a moment
  picks it, no click needed (a quick sweep across picks nothing). Moving onto
  any part makes it pop out, and on a Mac with a Force Touch trackpad you
  feel a light tap. Buttons such as Undo and Export still need a click.
- **Merged highlights** show (and export) each merged piece as its own
  paragraph.
- **Stickers and study stamps**: the wheel's sticker button opens two rings,
  set apart from the wheel: favourite study stamps inside, favourite
  stickers outside. Their first tile opens the sticker tray: about 1,700
  [OpenMoji](https://openmoji.org) stickers (CC BY-SA 4.0, in
  `assets/stickers`, rebuilt with `scripts/build-stickers.py`) with search
  and groups, plus the stamps (and your own words). ☆ puts one on the wheel.
  Click one, then click the page (Shift-click for more, Esc to stop). Drag a
  sticker to move it, or drag its corner dot to resize it. "Save PDF with
  marks" puts them in the PDF as pictures.
- **Icons**: the wheel's tools and buttons use [Phosphor Icons](https://phosphoricons.com)
  (duotone, MIT licence, in `assets/icons`), drawn from SVG with resvg at
  the exact pixel size so they stay sharp, each in its own colour.
- **App icon**: a tilted page with a highlight, a wavy underline and a
  blue sticky note with a small "m" (our own drawing, `assets/icon/markitpdf.svg`).
  The Mac .app uses `markitpdf.icns`, the Windows .exe has `markitpdf.ico`
  built in (`build.rs`), and the window sets it too. When packaging a Mac
  build by hand, fill `__BUILD__` in `packaging/macos/Info.plist` with a
  number that rises each build (e.g. `git rev-list --count HEAD`); macOS
  caches icons by bundle version and otherwise keeps a stale, blank icon.
- **Text boxes** have the same formatting bar as notes while you type in
  them (font, size 8–48, headings, bold, italic, underline, highlight,
  lists), plus text colour, background colour (on/off) and a border
  (on/off). Save PDF with marks draws the background and border, and the
  text without its formatting.
- **Notes**: each highlight, underline or screenshot gets a card on the
  right. Its note box starts three lines tall and always keeps two empty lines
  below your text, so it grows as soon as you start a new line. It saves
  by itself. Exporting Markdown copies the pictures into an `images` folder
  next to the file.
- **Merge highlights**: when on, new marks of the same colour and style are
  added to the selected note (or the newest one) instead of starting a new
  note. The note shows the merged text with `[...]` between parts.
- Click a mark on the page to find its note, or click a note's page link
  or quote to go to the page. Change a note's priority from its P label.
- **Export**: the wheel's Export button, or "Export notes" and "Save PDF
  with marks" at the bottom of the notes panel. Export Markdown writes all notes, grouped by priority, plus text boxes
  and sticky notes, to a `.md` file.
- Zoom with the wheel's − and +, Ctrl/Cmd + and −, Ctrl/Cmd 0, or a pinch.
- Copy selected text with Ctrl/Cmd+C, the popup's Copy button or the wheel's
  Copy button. Esc clears it.

Notes are saved per PDF, matched by the file's contents, so renaming or moving
a PDF keeps its notes:

- Windows: `%APPDATA%\MarkitPDF\MarkitPDF\data\docs\`
- macOS: `~/Library/Application Support/com.MarkitPDF.MarkitPDF/docs/`

### Send notes to Notion

**Send to Notion** under the notes (or on the wheel's menu) makes one Notion
page for the PDF: highlights as coloured quotes grouped by P1 to P4, notes with
their formatting (headings, bold, italic, underline, highlight, lists),
screenshots and diagrams as pictures, text boxes and sticky notes, and a
picture of every marked page. Sending again moves the old page to Notion's
trash and makes a fresh one.

The first time, a window walks you through it: make a personal token at
notion.so/developers/tokens, paste it, and press **Connect**. Notes go into a
private page called "MarkitPDF notes", which the app makes, or into a page you
link to. On a team workspace, its owner may have to allow tokens. An internal
connection's token also works, with a page shared with that connection.

Everyone who uses the app connects their own Notion. The token is kept in
the computer's own password store (Keychain on a Mac, Credential Manager on
Windows) or, on Android, in the app's private folder. It is never in this repository
or in the downloads; CI fails if one is committed. **Disconnect** in the same
window forgets it. Tokens run out after a year at most, and the app then asks
for a new one.

## On an Android phone

It is the same app, built from the same code, with the same tools, themes and
start screens. What differs is how fingers use it:

- Drag along the lines to mark text, drag up or down to scroll, and pinch to
  zoom. Dragging over text marks whole words.
- Hold a finger still to open the wheel there. It folds away again once you
  pick a tool or a colour, so that it doesn't cover the page.
- On a narrow screen the notes sit under the page, and draw.io and Google take
  the whole screen. The Back button closes what is open.
- Open a PDF from the app, or from another app with **Open with** or
  **Share**. MarkitPDF keeps its own copy of the PDFs in Recent, because phones
  take back access to the original.
- Notes stay on the phone. Android's own backup includes them, but not the
  Notion token.

To keep the download small, draw.io isn't packed in: the first diagram needs the
internet, and its files then stay on the phone. It also needs an up-to-date
Android System WebView, which Play Store updates.

## Build from source

1. Install Rust from <https://rustup.rs> (1.92 or newer). On Windows also
   install the "Desktop development with C++" tools from Visual Studio, as
   rustup suggests.
2. Get the PDF engine (PDFium) for your computer, from this `desktop` folder:
   - Windows (PowerShell): `.\scripts\fetch-pdfium.ps1`
   - macOS: `scripts/fetch-pdfium.sh`
3. Get draw.io for the Diagram button (about 90 MB, needs `git`):
   - Windows (PowerShell): `.\scripts\fetch-drawio.ps1`
   - macOS: `scripts/fetch-drawio.sh`
   Without it the app works, but diagrams can't open.
4. Get the reading voice (about 130 MB):
   - Windows (PowerShell): `.\scripts\fetch-voice.ps1`
   - macOS: `scripts/fetch-voice.sh`
   This also gets sherpa-onnx, which the build needs. Without the voice files,
   the computer's own voice reads aloud.

   The scripts check each download against `scripts/checksums.txt` (draw.io
   against a fixed commit) and delete a file that doesn't match.
5. Run it: `cargo run --release`
6. Run the tests: `cargo test`

On Linux, also install `libasound2-dev`, `libgtk-3-dev`,
`libwebkit2gtk-4.1-dev` and `libxkbcommon-dev` first. Diagrams need X11 there (not Wayland).

### Android

With the Android SDK (`ANDROID_HOME`), its NDK 28.2.13676358, JDK 17 or newer
and Gradle 8.13 or newer:

```sh
scripts/build-android.sh          # dist/MarkitPDF-android.apk, for phones
scripts/build-android.sh x86_64   # the same, for the emulator
```

A phone only updates an app signed with the same key, so builds to hand out
need `MARKITPDF_KEYSTORE`, `MARKITPDF_KEYSTORE_PASSWORD` and a rising
`MARKITPDF_BUILD` number; others are signed with this computer's debug key.
The key is not in the repository.

To see the phone layout on a computer, run
`MARKITPDF_PHONE=412x915 cargo run`; the mouse then works like one finger.

## How it's built

| Part | Choice | Why |
| --- | --- | --- |
| Window and UI | [egui](https://github.com/emilk/egui) via eframe | Pure Rust, native window drawn with the GPU on Windows (DirectX or Vulkan, with an OpenGL fallback) and macOS (Metal), one codebase. |
| PDF engine | [PDFium](https://pdfium.googlesource.com/pdfium/) via `pdfium-render` | The engine inside Chrome: renders real-world PDFs accurately and gives the position of every character, which highlighting needs. Ships as one library file next to the app. |
| Saving | JSON files in the app-data folder | No server or database needed. Files are written atomically, and an unreadable file is set aside rather than overwritten. |
| File dialogs | `rfd` | Uses the system's own Open/Save dialogs. |
| Diagrams | [draw.io](https://github.com/jgraph/drawio) (Apache License 2.0) in a [wry](https://github.com/tauri-apps/wry) web view | The full diagram editor, unchanged, in its official embed mode. The app serves its files from the `drawio` folder and talks to it with draw.io's JSON messages. |
| Reading aloud | [Supertonic 3](https://huggingface.co/Supertone/supertonic-3) (Open RAIL-M licence, in `packaging/voice/LICENSE`) through [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) (Apache License 2.0) | A small, natural voice, quicker than speech on an ordinary processor. Its licence forbids some uses, such as impersonating someone. |

Source layout:

- `src/model.rs`: highlights, notes, priorities, merging, Markdown export.
- `src/selection.rs`: which character is under the pointer, and the line boxes of a selection.
- `src/composite.rs`: paints highlights into the page image like a highlighter pen (multiply), so text stays dark.
- `src/pdf.rs`: loading PDFium, rendering pages, reading character positions.
- `src/store.rs`: saving notes per PDF and the recent list.
- `src/app.rs`: the window: pages, selection popup, notes panel.
- `src/wheel.rs`: the round, movable tool wheel (drawing, animation and hit testing).
- `src/export_pdf.rs`: saving a copy of the PDF with marks as annotations.
- `src/diagram.rs` and `src/diagram_bridge.js`: the draw.io panel (web view, file serving, messages).

- `src/apart.rs` and `src/lockdown.rs`: the PDF reader's own process, and what it may not do.
- `src/secret.rs`: the Notion token in the computer's password store.
- `src/update.rs`: looking for a newer version.

## Keeping it safe

- PDFium reads each PDF in a separate process that can't use the network,
  write files or start programs (App Sandbox rules on a Mac, an AppContainer on
  Windows). On Android it runs inside the app, which Android itself sandboxes.
- Links open only if they are web pages.
- The diagram panel can't reach the internet.
- Once a day the app asks GitHub which version is the newest, and shows a small
  notice if there is a newer one. It sends nothing about you or your PDFs.
- Publishing a release needs a tag that matches the version in `Cargo.toml`
  (`v0.2.0` for 0.2.0). Its downloads carry a build attestation, which
  `gh attestation verify <file> --repo senshubham-creates/MarkitPDF` checks.

draw.io is © JGraph Ltd and draw.io AG, licensed under the Apache License
2.0 (a copy ships as `drawio/LICENSE`). MarkitPDF bundles it unmodified;
"draw.io" and "diagrams.net" are their trademarks, and MarkitPDF is not
made or endorsed by them.

## What's in this first version, and what's next

The web app (React, Express, Firebase, Postgres) has more features than this
first version. They are planned in phases:

1. **Done (this version):** open real PDFs, smooth scrolling and zoom, select
   text, P1 to P4 highlights, notes that grow and autosave, Merge highlights,
   per-document saving, recent documents switcher, Markdown export, Windows
   and macOS builds.
2. **Next:** search in the PDF, a sidebar with page thumbnails and an
   outline, area (box) highlights, tags on notes, and remembering the zoom
   level. (Text boxes, underline, pen, sticky notes, undo, saving a marked
   PDF copy and Send to Notion are now done.)
3. **Later:** themes (light, dark, sepia, high contrast), sync between
   computers (the web app used Firebase sign-in and Postgres; a desktop app
   can sync through a small service or a shared folder), and opening PDFs
   from Finder's "Open With" on macOS.
4. **Release:** signed and notarised installers (`.msi` for Windows, `.dmg`
   for macOS), app icons, and automatic updates.

Known limits right now: a selection stays on one page (Merge highlights can
link parts across pages), pages are rendered on the main thread (fine for
normal documents, slower on very heavy scanned pages), and rotated pages may
place highlights incorrectly.

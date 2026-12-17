# MarkitPDF for Windows and macOS (Rust)

MarkitPDF is a desktop app for reading PDFs, highlighting what matters by
priority (P1 to P4), and keeping a note with each highlight. This folder is a
native rewrite of the web app in Rust. It runs on Windows and macOS with no
browser, server or account.

## Download and run

Every push builds the app on GitHub Actions. Open the latest **Desktop app**
run on the repository's Actions tab and download the file for your computer:

| Computer | Download | Then |
| --- | --- | --- |
| Windows 10/11 | `MarkitPDF-windows-x64` | Unzip, then double-click `MarkitPDF.exe`. Keep `pdfium.dll` in the same folder. |
| Mac with Apple silicon (M1 and later) | `MarkitPDF-macos-apple-silicon` | Unzip, then drag `MarkitPDF.app` to Applications. |
| Mac with Intel | `MarkitPDF-macos-intel` | Same as above. |

The builds are not signed yet. Windows SmartScreen may say "Windows protected
your PC": click **More info**, then **Run anyway**. On a Mac, the first time,
right-click the app and choose **Open** (on macOS 15, open it once, then go to
System Settings, Privacy & Security, and click **Open Anyway**).

## Using it

- **The tool wheel**: all tools live in a round wheel that floats over the
  page, like the brush wheel in a drawing app. There is no toolbar along the
  top.
  - Tap the coloured middle to open or close it. Closed, it is a small dot.
  - Drag any part of it to move it anywhere in the window.
  - The inner disc zooms: − and +, and tap the percentage for 100%.
  - The ring holds the tools: Merge highlights, Copy, Export, Notes (show or
    hide the notes panel), Recent and Open.
  - The four highlight colours (P1 to P4) sit around the outside. Tap one to
    choose it; if text is selected, it is highlighted in that colour.
  - Where the wheel is, whether it is open, the colour, Merge and Notes are
    remembered the next time you open the app.
- **Open a PDF** with the blue button or the wheel's Open tool, Ctrl+O (Cmd+O on a Mac), by dropping a
  PDF on the window, or from the wheel's Recent tool. On Windows you can also run
  `MarkitPDF.exe path\to\file.pdf`.
- **Highlight**: drag across text, then pick P1, P2, P3 or P4 in the popup or
  on the wheel, press 1 to 4, or press Enter for the wheel's colour. Highlights have no outline and the text under them stays crisp.
- **Notes**: each highlight gets a card on the right. Type in its note box; it
  grows as you write and saves by itself.
- **Merge highlights**: with the wheel's Merge tool on (it turns dark), new highlights of the same priority
  are added to the selected note (or the newest one) instead of starting a new
  note. The note shows the merged text with `[...]` between parts.
- Click a highlight on the page to find its note, or click a note's page link
  or quote to go to the page. Change a note's priority from its P label.
- **Export** writes all notes, grouped by priority, to a `.md` file.
- Zoom with the wheel's − and +, Ctrl/Cmd + and −, Ctrl/Cmd 0, or a pinch.
- Copy selected text with Ctrl/Cmd+C, the popup's Copy button or the wheel's
  Copy tool. Esc clears it.

Notes are saved per PDF, matched by the file's contents, so renaming or moving
a PDF keeps its notes:

- Windows: `%APPDATA%\MarkitPDF\MarkitPDF\data\docs\`
- macOS: `~/Library/Application Support/com.MarkitPDF.MarkitPDF/docs/`

## Build from source

1. Install Rust from <https://rustup.rs> (1.88 or newer). On Windows also
   install the "Desktop development with C++" tools from Visual Studio, as
   rustup suggests.
2. Get the PDF engine (PDFium) for your computer, from this `desktop` folder:
   - Windows (PowerShell): `.\scripts\fetch-pdfium.ps1`
   - macOS: `scripts/fetch-pdfium.sh`
3. Run it: `cargo run --release`
4. Run the tests: `cargo test`

On Linux, also install `libgtk-3-dev` and `libxkbcommon-dev` first.

## How it's built

| Part | Choice | Why |
| --- | --- | --- |
| Window and UI | [egui](https://github.com/emilk/egui) via eframe | Pure Rust, native window drawn with the GPU on Windows (DirectX or Vulkan, with an OpenGL fallback) and macOS (Metal), one codebase. |
| PDF engine | [PDFium](https://pdfium.googlesource.com/pdfium/) via `pdfium-render` | The engine inside Chrome: renders real-world PDFs accurately and gives the position of every character, which highlighting needs. Ships as one library file next to the app. |
| Saving | JSON files in the app-data folder | No server or database needed. Files are written atomically, and an unreadable file is set aside rather than overwritten. |
| File dialogs | `rfd` | Uses the system's own Open/Save dialogs. |

Source layout:

- `src/model.rs`: highlights, notes, priorities, merging, Markdown export.
- `src/selection.rs`: which character is under the pointer, and the line boxes of a selection.
- `src/composite.rs`: paints highlights into the page image like a highlighter pen (multiply), so text stays dark.
- `src/pdf.rs`: loading PDFium, rendering pages, reading character positions.
- `src/store.rs`: saving notes per PDF and the recent list.
- `src/app.rs`: the window: pages, selection popup, notes panel.
- `src/wheel.rs`: the round, movable tool wheel (drawing and hit testing).

## What's in this first version, and what's next

The web app (React, Express, Firebase, Postgres) has more features than this
first version. They are planned in phases:

1. **Done (this version):** open real PDFs, smooth scrolling and zoom, select
   text, P1 to P4 highlights, notes that grow and autosave, Merge highlights,
   per-document saving, recent documents switcher, Markdown export, Windows
   and macOS builds.
2. **Next:** search in the PDF, a sidebar with page thumbnails and an
   outline, text boxes and area (box) highlights on the page, underline style,
   tags on notes, Notion export (Markdown, CSV and JSON like the web app),
   saving a copy of the PDF with highlights built in, undo, and remembering
   the zoom level.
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

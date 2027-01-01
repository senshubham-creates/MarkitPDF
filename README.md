<p align="center"><img src="docs/media/icon.svg" width="110" alt="MarkitPDF icon"></p>

<h1 align="center">MarkitPDF</h1>

<p align="center">Read a PDF, mark what matters, and keep a note beside every mark.<br>For Mac and Windows. It works without an account.</p>

<p align="center"><a href="https://github.com/senshubham-creates/MarkitPDF/releases/latest"><b>Download for Mac or Windows</b></a></p>

[![Moments from the MarkitPDF film](docs/media/film-preview.webp)](https://github.com/senshubham-creates/MarkitPDF/raw/main/docs/media/MarkitPDF-film.mp4)

[Download the full film](https://github.com/senshubham-creates/MarkitPDF/raw/main/docs/media/MarkitPDF-film.mp4) (4 minutes, with sound, 34 MB).

## Features

### Marking a PDF

- Highlight, underline or wavy-underline text in one drag. Red is critical (P1), blue is important (P2), yellow is standard (P3) and grey is for later (P4). The colours were chosen to stay apart for colour-blind eyes, and there is a full colour ring too.
- Draw with a pen, and add text boxes, sticky notes, study stamps and about 1,700 stickers.
- There is no toolbar along the top. Right-click and the tools open at your cursor, or turn the wheel off and they appear above the text you select.

### Notes

- Every highlight gets a note beside it, which grows as you type and saves by itself. Notes have fonts, headings, lists and links.
- Merge joins highlights from different places into one note.
- Take a screenshot of any part of a page, or drag in a picture from the Google panel, and it goes into a note.
- Draw diagrams for a note with draw.io, which is built in and works offline.

### Reading

- Contents, page pictures, figures, bookmarks and search, across one PDF or all your notes.
- Two PDFs side by side.
- Read aloud in ten natural voices that run on your computer.
- Click a citation such as [2] to see its reference.
- Dark pages for night reading.

### Studying, saving and sharing

- Turn highlights into flashcards, and export them to Anki.
- Save a copy of the PDF with your marks in it, or export your notes as Markdown.
- Send notes to your own Notion.
- Sync notes between computers through your own Google Drive, OneDrive or iCloud Drive folder.
- Reorder, rotate, delete, split and combine pages.

### Themes

Glass in six colours, Frosted glass, Classic, Matte black, Ink and paper, and Shōnen Burst. You can put your own picture behind any of them.

| | |
| --- | --- |
| ![Start screen with the last PDF you read](docs/media/start-screen.jpg) | ![Tool wheel with the colour ring open](docs/media/tool-wheel.jpg) |
| ![A flashcard made from a highlight](docs/media/flashcards.jpg) | ![Shōnen Burst theme](docs/media/theme-shonen-burst.jpg) |

## Install

Get the zip for your computer from the [latest release](https://github.com/senshubham-creates/MarkitPDF/releases/latest).

| Computer | File | Then |
| --- | --- | --- |
| Mac with Apple silicon (M1 or later) | `MarkitPDF-macos-apple-silicon.zip` | Unzip it and drag `MarkitPDF.app` to Applications |
| Mac with Intel | `MarkitPDF-macos-intel.zip` | Same as above |
| Windows 10 or 11 | `MarkitPDF-windows-x64.zip` | Unzip it and open `MarkitPDF.exe`, keeping the other files in the same folder |

The app isn't signed by Apple or Microsoft yet, so the first time you open it your computer will warn you.

- On a Mac, open it once, then go to System Settings > Privacy & Security and click **Open Anyway**.
- On Windows, click **More info**, then **Run anyway**.

The Windows version is built and passes its automatic tests, but it hasn't had much use on real PCs yet. If something breaks, please [open an issue](https://github.com/senshubham-creates/MarkitPDF/issues).

## Code

The app is written in Rust and lives in [`desktop/`](desktop/README.md), which has the full guide and the steps to build it. The rest of the repository is the earlier web version.

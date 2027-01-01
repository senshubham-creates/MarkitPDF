//! Reading PDFs in a program of its own, shut off from your files and the
//! internet, as web browsers do. A PDF made to break the PDF engine then
//! finds nothing to take and nowhere to send it, and at worst that one PDF
//! stops working.
//!
//! The app starts itself again with [`ARG`] for each open PDF and talks to it
//! over its standard input and output. That copy loads PDFium, gives up its
//! rights ([`crate::lockdown`]) and only then gets the PDF. What it answers
//! isn't trusted either: the sizes, links and letters are checked here.
//!
//! A message is two lengths (4 and 8 bytes), a JSON part, and raw bytes such
//! as a PDF or a picture. Android keeps each app apart already, so there the
//! PDF is read in the app itself.

use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::arrange::Place;
use crate::lockdown::{self, Program};
use crate::model::DocState;
use crate::pdf::Local;

/// Starts the program as a PDF reader.
pub const ARG: &str = "--read-pdf";
/// Changes when the messages do.
const VERSION: u32 = 1;
/// Longest answer waited for. A PDF that takes longer is given up on.
const PATIENCE: Duration = Duration::from_secs(120);
/// Largest parts of a message that are taken.
const MAX_TEXT: u64 = 256 << 20;
const MAX_BYTES: u64 = 4 << 30;

#[derive(Serialize, Deserialize)]
pub(crate) enum Ask {
    /// The bytes are the PDF. The rest is about the PDF opened last.
    Open,
    Outline,
    Links(usize),
    Render(usize, u32),
    Chars(usize),
    Lines(usize),
    /// The bytes are a PDF: a copy with these notes in it.
    Marks(Box<DocState>),
    /// The bytes are PDFs of these lengths, one after the other: a new one
    /// from their pages.
    Pages(Vec<usize>, Vec<Place>),
}

#[derive(Serialize, Deserialize)]
struct Hello {
    version: u32,
    /// Whether it gave up its rights.
    locked: bool,
    /// Why it can't read PDFs.
    error: Option<String>,
}

fn send<T: Serialize>(to: &mut impl Write, head: &T, bytes: &[u8]) -> io::Result<()> {
    let head = serde_json::to_vec(head)?;
    to.write_all(&(head.len() as u32).to_le_bytes())?;
    to.write_all(&(bytes.len() as u64).to_le_bytes())?;
    to.write_all(&head)?;
    to.write_all(bytes)?;
    to.flush()
}

fn receive(from: &mut impl Read) -> io::Result<(Vec<u8>, Vec<u8>)> {
    let (mut a, mut b) = ([0; 4], [0; 8]);
    from.read_exact(&mut a)?;
    from.read_exact(&mut b)?;
    let (head, bytes) = (u64::from(u32::from_le_bytes(a)), u64::from_le_bytes(b));
    if head > MAX_TEXT || bytes > MAX_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut part = |len: u64| {
        // (Grows as it comes, whatever length was claimed.)
        let mut out = Vec::with_capacity(len.min(64 << 20) as usize);
        from.by_ref().take(len).read_to_end(&mut out)?;
        if out.len() as u64 == len {
            Ok(out)
        } else {
            Err(io::Error::from(io::ErrorKind::UnexpectedEof))
        }
    };
    Ok((part(head)?, part(bytes)?))
}

// ----- the reader's side ------------------------------------------------------

/// Reads PDFs for the app that started this program, until it goes away.
pub fn serve() -> ! {
    let (mut input, mut output) = (io::stdin().lock(), io::stdout().lock());
    // PDFium is loaded first: afterwards its file is out of reach.
    let error = crate::pdf::pdfium().err().map(|e| format!("{e:#}"));
    let hello = Hello {
        version: VERSION,
        locked: lockdown::lock(),
        error,
    };
    let mut ok = send(&mut output, &hello, &[]).is_ok();
    let mut doc = None;
    while ok && let Ok((ask, bytes)) = receive(&mut input) {
        let answer = serde_json::from_slice(&ask)
            .map_err(anyhow::Error::from)
            .and_then(|ask| answer(&mut doc, ask, bytes));
        ok = match answer {
            Ok((head, bytes)) => send(&mut output, &Ok::<_, String>(head), &bytes),
            Err(e) => send(&mut output, &Err::<(), _>(format!("{e:#}")), &[]),
        }
        .is_ok();
    }
    std::process::exit(0)
}

fn answer(
    doc: &mut Option<Local>,
    ask: Ask,
    bytes: Vec<u8>,
) -> Result<(serde_json::Value, Vec<u8>)> {
    let none = Vec::new;
    if let Ask::Open = ask {
        let (d, opened) = Local::open(bytes)?;
        *doc = Some(d);
        return Ok((serde_json::to_value(opened)?, none()));
    }
    let open = || doc.as_ref().context("no PDF is open");
    Ok(match ask {
        Ask::Open => unreachable!("done above"),
        Ask::Outline => (serde_json::to_value(open()?.outline())?, none()),
        Ask::Links(page) => (serde_json::to_value(open()?.links(page)?)?, none()),
        Ask::Render(page, width) => {
            let (w, h, rgba) = open()?.render(page, width)?;
            (serde_json::to_value((w, h))?, rgba)
        }
        Ask::Chars(page) => {
            let chars = open()?.chars(page)?;
            (().into(), crate::selection::pack(&chars))
        }
        Ask::Lines(page) => (serde_json::to_value(open()?.lines(page))?, none()),
        Ask::Marks(state) => (
            ().into(),
            crate::export_pdf::with_marks_here(&bytes, &state)?,
        ),
        Ask::Pages(lengths, places) => {
            let mut rest = bytes.as_slice();
            let mut sources = Vec::new();
            for n in lengths {
                let (one, after) = rest.split_at_checked(n).context("a PDF is cut short")?;
                sources.push(one);
                rest = after;
            }
            (().into(), crate::arrange::pages_here(&sources, &places)?)
        }
    })
}

// ----- the app's side ---------------------------------------------------------

/// The program to start; not set, PDFs are read in this one.
static PROGRAM: OnceLock<PathBuf> = OnceLock::new();
/// One started ahead of time, as starting takes a moment.
static SPARE: Mutex<Option<Reader>> = Mutex::new(None);

/// From now on PDFs are read by `program`, which must call [`serve`] when it
/// is started with [`ARG`].
pub fn read_with(program: PathBuf) {
    let _ = PROGRAM.set(program);
}

pub(crate) fn is_on() -> bool {
    PROGRAM.get().is_some()
}

type Answer = io::Result<(Vec<u8>, Vec<u8>)>;

/// A running PDF reader. It stops when this is dropped.
pub(crate) struct Reader {
    program: Program,
    answers: Receiver<Answer>,
    locked: bool,
}

impl Reader {
    fn start() -> Result<Reader> {
        let path = PROGRAM.get().context("PDFs aren't read apart")?;
        let (program, mut output) =
            lockdown::start(path, ARG).context("The PDF reader could not start")?;
        let (tx, answers) = channel();
        std::thread::spawn(move || {
            loop {
                let got = receive(&mut output);
                let over = got.is_err();
                if tx.send(got).is_err() || over {
                    break;
                }
            }
        });
        let mut reader = Reader {
            program,
            answers,
            locked: false,
        };
        let (hello, _) = reader.next()?;
        let hello: Hello = serde_json::from_slice(&hello)?;
        ensure!(
            hello.version == VERSION,
            "MarkitPDF was updated: close it and open it again"
        );
        if let Some(e) = hello.error {
            bail!(e);
        }
        reader.locked = hello.locked || reader.program.locked();
        Ok(reader)
    }

    /// One that is ready, and another is started for the next time.
    pub(crate) fn take() -> Result<Reader> {
        let spare = SPARE.lock().ok().and_then(|mut s| s.take());
        let reader = match spare {
            Some(r) => r,
            None => Reader::start()?,
        };
        std::thread::spawn(prepare);
        Ok(reader)
    }

    fn next(&mut self) -> Result<(Vec<u8>, Vec<u8>)> {
        match self.answers.recv_timeout(PATIENCE) {
            Ok(Ok(answer)) => Ok(answer),
            Ok(Err(_)) => bail!("the PDF reader stopped: this PDF may be damaged"),
            Err(_) => {
                self.program.stop();
                bail!("the PDF reader took too long and was stopped")
            }
        }
    }

    pub(crate) fn ask<T: for<'a> Deserialize<'a>>(
        &mut self,
        ask: &Ask,
        bytes: &[u8],
    ) -> Result<(T, Vec<u8>)> {
        send(self.program.input(), ask, bytes)
            .map_err(|_| anyhow!("the PDF reader stopped: this PDF may be damaged"))?;
        let (head, bytes) = self.next()?;
        let head: Result<T, String> = serde_json::from_slice(&head)?;
        Ok((head.map_err(|e| anyhow!(e))?, bytes))
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.program.stop();
    }
}

fn prepare() {
    if SPARE.lock().is_ok_and(|s| s.is_some()) {
        return;
    }
    if let Ok(r) = Reader::start()
        && let Ok(mut spare) = SPARE.lock()
    {
        *spare = Some(r);
    }
}

/// Starts a reader to see that it works. Returns whether it is shut off
/// (always true where PDFs are read in the app).
pub(crate) fn check() -> Result<bool> {
    let reader = Reader::start()?;
    let locked = reader.locked || cfg!(target_os = "linux");
    if let Ok(mut spare) = SPARE.lock() {
        *spare = Some(reader);
    }
    Ok(locked)
}

/// For the test of the lock, not in release builds: started with
/// [`TRY_ARG`], the program locks itself as the PDF reader does and says what
/// it can still do.
#[cfg(debug_assertions)]
pub mod tries {
    use super::*;
    use std::io::BufRead;

    pub const TRY_ARG: &str = "--try-lock";

    /// Reads a port to connect to and a file to touch from its input.
    pub fn serve() -> ! {
        let mut line = String::new();
        let _ = io::stdin().lock().read_line(&mut line);
        let locked = lockdown::lock();
        if let Some((port, file)) = line.trim_end().split_once(' ') {
            let done = attempt(port.parse().unwrap_or(0), file.as_ref());
            println!("{locked} {done:?}");
        }
        std::process::exit(0)
    }

    /// Whether it can read the file, write beside it, connect to this port
    /// of this computer, and start a program.
    pub fn attempt(port: u16, file: &std::path::Path) -> [bool; 4] {
        let program = if cfg!(windows) {
            r"C:\Windows\System32\whoami.exe"
        } else {
            "/usr/bin/true"
        };
        let beside = file.with_extension("new");
        [
            std::fs::read(file).is_ok(),
            std::fs::write(beside, "x").is_ok(),
            std::net::TcpStream::connect(("127.0.0.1", port)).is_ok(),
            std::process::Command::new(program).output().is_ok(),
        ]
    }
}

/// A copy of a PDF with the notes in it.
pub(crate) fn with_marks(pdf: &[u8], state: &DocState) -> Result<Vec<u8>> {
    let ask = Ask::Marks(Box::new(state.clone()));
    Ok(Reader::take()?.ask::<()>(&ask, pdf)?.1)
}

/// A new PDF from the pages of others.
pub(crate) fn pages(sources: &[&[u8]], places: &[Place]) -> Result<Vec<u8>> {
    let lengths = sources.iter().map(|s| s.len()).collect();
    let ask = Ask::Pages(lengths, places.to_vec());
    Ok(Reader::take()?.ask::<()>(&ask, &sources.concat())?.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_arrive_whole_or_not_at_all() {
        let mut buf = Vec::new();
        send(&mut buf, &"hi", b"bytes").unwrap();
        let (head, bytes) = receive(&mut buf.as_slice()).unwrap();
        assert_eq!(
            (head.as_slice(), bytes.as_slice()),
            (&b"\"hi\""[..], &b"bytes"[..])
        );
        assert!(receive(&mut &buf[..buf.len() - 1]).is_err());
        // A length that can't be true is refused, not made room for.
        buf[4..12].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(receive(&mut buf.as_slice()).is_err());
    }
}

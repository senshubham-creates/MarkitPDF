//! The PDF reader as a program of its own: it gives the same as reading the
//! PDF in place, it is shut off, and it can fail without taking the app along.
#![cfg(not(target_os = "android"))]

use std::path::PathBuf;

use markitpdf::model::{DocState, Ink, PageRect, Segment, Style, new_id, now_string};
use markitpdf::pdf::PdfDoc;
use markitpdf::{apart, arrange, export_pdf, lockdown, pdf};

fn fixture(name: &str) -> Vec<u8> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/");
    std::fs::read(format!("{dir}{name}")).unwrap()
}

/// Everything in one test: how PDFs are read is set once for the program.
#[test]
fn reads_pdfs_apart() {
    if let Err(e) = pdf::pdfium() {
        assert!(std::env::var("MARKITPDF_REQUIRE_PDFIUM").is_err(), "{e:#}");
        return;
    }
    let mut here = PdfDoc::open(fixture("sample.pdf")).unwrap();
    let here_outline = PdfDoc::open(fixture("outline.pdf")).unwrap().outline();

    apart::read_with(PathBuf::from(env!("CARGO_BIN_EXE_markitpdf")));
    assert!(pdf::ready().unwrap(), "the reader isn't shut off");
    let mut there = PdfDoc::open(fixture("sample.pdf")).unwrap();
    assert_eq!(there.page_sizes, here.page_sizes);
    assert_eq!(there.title(), here.title());
    for page in 0..here.page_count() {
        assert_eq!(there.chars(page), here.chars(page));
        assert_eq!(there.lines(page), here.lines(page));
        assert_eq!(there.links(page), here.links(page));
        // Letters look the same: its fonts are still in reach. (Their soft
        // edges differ by a shade or two between programs.)
        let (a, b) = (there.render(page, 800), here.render(page, 800));
        let (a, b) = (a.unwrap(), b.unwrap());
        assert_eq!((a.0, a.1), (b.0, b.1));
        let most = a.2.iter().zip(&b.2).map(|(x, y)| x.abs_diff(*y)).max();
        assert!(most.unwrap() < 10, "{most:?}");
    }
    let other = PdfDoc::open(fixture("outline.pdf")).unwrap();
    assert_eq!(other.outline(), here_outline);
    assert!(other.render(99, 100).is_err() && other.render(0, 100).is_ok());

    // A broken PDF is an error, and the next one opens.
    assert!(PdfDoc::open(b"%PDF-1.7 broken".to_vec()).is_err());

    // Changing PDFs works there too.
    let mut state = DocState::new();
    let seg = Segment {
        id: new_id(),
        page: 0,
        char_start: 0,
        char_end: 5,
        rects: vec![PageRect {
            x: 72.0,
            y: 100.0,
            w: 90.0,
            h: 14.0,
        }],
        text: "Some".into(),
        created_at: now_string(),
    };
    state.add_highlight(seg, Ink::default(), Style::default(), None, &now_string());
    let bytes = fixture("sample.pdf");
    let marked = PdfDoc::open(export_pdf::with_marks(&bytes, &state).unwrap()).unwrap();
    assert!(marked.render(0, 400).unwrap() != here.render(0, 400).unwrap());
    let source = arrange::Source {
        bytes: &bytes,
        state: &state,
        outline: &[],
        page_sizes: &here.page_sizes,
    };
    let place = arrange::Place {
        src: 0,
        page: 1,
        turn: 1,
    };
    let (turned, _) = arrange::build(&[source], &[place]).unwrap();
    let (w, h) = here.page_sizes[1];
    assert_eq!(PdfDoc::open(turned).unwrap().page_sizes, [(h, w)]);
}

/// What a locked program can't do, and this one can.
#[test]
fn a_locked_program_reaches_nothing() {
    use std::io::{Read, Write};
    let dir = tempfile::tempdir().unwrap();
    let secret = dir.path().join("secret.txt");
    std::fs::write(&secret, "secret").unwrap();
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    assert_eq!(apart::tries::attempt(port, &secret), [true; 4]);
    if cfg!(target_os = "linux") {
        return; // Only used for development, and not locked.
    }
    let exe = PathBuf::from(env!("CARGO_BIN_EXE_markitpdf"));
    let (mut program, mut out) = lockdown::start(&exe, apart::tries::TRY_ARG).unwrap();
    writeln!(program.input(), "{port} {}", secret.display()).unwrap();
    let mut said = String::new();
    out.read_to_string(&mut said).unwrap();
    let (locked, done) = said.trim().split_once(' ').expect("an answer");
    assert!(locked == "true" || program.locked(), "{said}");
    assert_eq!(done, "[false, false, false, false]");
}

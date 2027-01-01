//! Sends a PDF's notes to Notion as one page: highlights as coloured
//! quotes, notes with their formatting (headings, bold, lists…), screenshots
//! and diagrams as pictures, text boxes and sticky notes, and a picture of
//! every marked page.
//!
//! It uses Notion's web API with an internal connection's secret, which you
//! paste once, and a Notion page that the connection can see: notes go in
//! as pages inside it. Sending the same PDF again moves its last page to
//! Notion's trash and makes a fresh one, so the page always matches.

use crate::model::{DocState, Excerpt, MarkKind, Priority, Style};
use crate::rich::{self, Block, List};
use anyhow::{Context as _, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::Duration;

/// The API version this code is written for.
const NOTION_VERSION: &str = "2026-03-11";
/// Where a new connection is made.
pub const CONNECTIONS_URL: &str = "https://www.notion.so/profile/integrations";
/// Most blocks Notion takes in one request.
const CHUNK: usize = 100;
/// Most characters in one piece of rich text.
const TEXT_LIMIT: usize = 2000;
/// Width of the pictures of marked pages, in pixels.
const PAGE_SHOT_WIDTH: u32 = 1400;

/// A Notion page notes can go into.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Target {
    pub id: String,
    pub title: String,
}

/// What is kept between runs, in `notion.json` in the app's folder.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// The connection's secret ("ntn_…").
    pub token: String,
    /// The page notes go into.
    pub parent: Option<Target>,
    /// The Notion page made for each PDF (by document id), replaced when the
    /// PDF is sent again.
    pub pages: HashMap<String, String>,
}

impl Config {
    fn path(root: &Path) -> PathBuf {
        root.join("notion.json")
    }

    pub fn load(root: &Path) -> Config {
        std::fs::read(Self::path(root))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    /// Saves the settings. The file holds the Notion secret, so only you
    /// can read it (0600 on Mac and Linux; on Windows the app's data folder
    /// is already private to your account).
    pub fn save(&self, root: &Path) -> Result<()> {
        use std::io::Write as _;
        let path = Self::path(root);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
            options.mode(0o600);
            // A file made before (with wider permissions) is narrowed too.
            if path.exists() {
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
            }
        }
        let mut file = options.open(&path)?;
        file.write_all(&serde_json::to_vec_pretty(self)?)?;
        Ok(())
    }

    pub fn ready(&self) -> bool {
        !self.token.trim().is_empty() && self.parent.is_some()
    }
}

/// A page id from a Notion link or a bare id ("…-1a2b3c…" with 32 hex digits).
pub fn page_id_from(link: &str) -> Option<String> {
    let path = link.split(['?', '#']).next().unwrap_or(link);
    let hex: String = path
        .rsplit(['/', '-'])
        .flat_map(|part| {
            let h: String = part.chars().filter(|c| *c != '-').collect();
            (h.len() >= 32).then_some(h)
        })
        .next()
        .or_else(|| {
            let h: String = path.chars().filter(|c| c.is_ascii_hexdigit()).collect();
            (h.len() == 32).then_some(h)
        })?;
    let hex = &hex[hex.len() - 32..];
    hex.chars()
        .all(|c| c.is_ascii_hexdigit())
        .then(|| hex.to_ascii_lowercase())
}

// ----- the page's blocks ------------------------------------------------------

/// A block to send, or a picture that must be uploaded first.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Block(Value),
    /// A picture file (PNG) with its caption.
    Picture {
        path: PathBuf,
        caption: String,
    },
    /// A picture of this page (zero-based) with the marks drawn on it.
    PageShot(usize),
}

/// Notion's colour name nearest to a colour.
pub fn colour_name(rgb: [u8; 3]) -> &'static str {
    const NAMED: [(&str, [u8; 3]); 9] = [
        ("gray", [155, 154, 151]),
        ("brown", [140, 46, 0]),
        ("orange", [217, 115, 13]),
        ("yellow", [223, 171, 1]),
        ("green", [15, 123, 108]),
        ("blue", [11, 110, 153]),
        ("purple", [105, 64, 165]),
        ("pink", [173, 26, 114]),
        ("red", [224, 62, 62]),
    ];
    // Greys (no strong hue) are gray; otherwise the nearest hue.
    let [r, g, b] = rgb.map(|v| v as f32 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    if max - min < 0.12 {
        return "gray";
    }
    let hue = |r: f32, g: f32, b: f32| {
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let d = (max - min).max(1e-6);
        let h = if max == r {
            ((g - b) / d).rem_euclid(6.0)
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        h * 60.0
    };
    let h = hue(r, g, b);
    NAMED[1..]
        .iter()
        .min_by(|a, b| {
            let d = |c: [u8; 3]| {
                let [r, g, b] = c.map(|v| v as f32 / 255.0);
                let x = (hue(r, g, b) - h).abs();
                x.min(360.0 - x)
            };
            d(a.1).total_cmp(&d(b.1))
        })
        .map_or("gray", |n| n.0)
}

fn priority_colour(p: Priority) -> &'static str {
    match p {
        Priority::P1 => "red",
        Priority::P2 => "blue",
        Priority::P3 => "yellow",
        Priority::P4 => "gray",
    }
}

fn excerpt_colour(e: &Excerpt) -> &'static str {
    match (e.priority, e.colour) {
        (Some(p), _) => priority_colour(p),
        (None, Some(c)) => colour_name(c),
        (None, None) => "yellow",
    }
}

/// One piece of rich text (split if longer than Notion allows).
fn text_parts(text: &str, annotations: Value, out: &mut Vec<Value>) {
    let chars: Vec<char> = text.chars().collect();
    for piece in chars.chunks(TEXT_LIMIT) {
        out.push(json!({
            "type": "text",
            "text": { "content": piece.iter().collect::<String>() },
            "annotations": annotations,
        }));
    }
}

/// Rich text for formatted runs of a note line.
pub fn rich_text(spans: &[rich::Span], italic_all: bool) -> Vec<Value> {
    let mut out = Vec::new();
    for s in spans {
        text_parts(
            &s.text,
            json!({
                "bold": s.bold,
                "italic": s.italic || italic_all,
                "underline": s.underline,
                "strikethrough": false,
                "code": false,
                "color": if s.highlight { "yellow_background" } else { "default" },
            }),
            &mut out,
        );
    }
    out.truncate(100);
    out
}

fn plain_text(text: &str, color: &str, italic: bool, bold: bool) -> Vec<Value> {
    let mut out = Vec::new();
    text_parts(
        text,
        json!({
            "bold": bold, "italic": italic, "underline": false,
            "strikethrough": false, "code": false, "color": color,
        }),
        &mut out,
    );
    out
}

fn block(kind: &str, rich: Vec<Value>, color: &str) -> Value {
    json!({
        "object": "block",
        "type": kind,
        kind: { "rich_text": rich, "color": color },
    })
}

/// A note's link, on a line of its own.
fn link_line(l: &crate::model::Link) -> Value {
    let mut rich = plain_text(l.label(), "default", false, false);
    for part in &mut rich {
        part["text"]["link"] = json!({ "url": l.url });
    }
    block("bulleted_list_item", rich, "default")
}

/// A small grey line, e.g. "Page 3".
fn caption(text: &str) -> Value {
    block(
        "paragraph",
        plain_text(text, "gray", true, false),
        "default",
    )
}

/// A note's text as Notion blocks, with its formatting.
pub fn note_blocks(note: &str) -> Vec<Value> {
    let mut out = Vec::new();
    for line in rich::parse(note.trim()) {
        if line.spans.iter().all(|s| s.text.trim().is_empty()) {
            continue;
        }
        let sub = line.block == Block::Sub;
        let rt = rich_text(&line.spans, sub);
        let b = match (line.block, line.list) {
            (Block::H1, _) => block("heading_1", rt, "default"),
            (Block::H2, _) => block("heading_2", rt, "default"),
            (Block::H3, _) => block("heading_3", rt, "default"),
            (_, Some((List::Number, _))) => block("numbered_list_item", rt, "default"),
            (_, Some(_)) => block("bulleted_list_item", rt, "default"),
            (Block::Sub, None) => block("paragraph", rt, "gray"),
            (Block::Normal, None) => block("paragraph", rt, "default"),
        };
        out.push(b);
    }
    out
}

/// The highlighted words of an excerpt as a coloured quote.
fn quote(e: &Excerpt) -> Option<Value> {
    if e.style == Style::Area {
        return None;
    }
    let text = e.merged_text().replace("\n\n", "\n");
    if text.trim().is_empty() {
        return None;
    }
    let colour = excerpt_colour(e);
    let highlight = e.style == Style::Highlight;
    let mut rt = Vec::new();
    text_parts(
        &text,
        json!({
            "bold": false, "italic": false,
            "underline": !highlight,
            "strikethrough": false, "code": false,
            "color": if highlight { format!("{colour}_background") } else { colour.to_string() },
        }),
        &mut rt,
    );
    rt.truncate(100);
    Some(block("quote", rt, "default"))
}

/// Everything a PDF's notes become in Notion, in order.
pub fn page_items(state: &DocState, image_dir: &Path, sent_on: &str) -> Vec<Item> {
    let mut items = vec![Item::Block(caption(&format!(
        "Notes from MarkitPDF, sent {sent_on}"
    )))];
    let order = state.sorted_ids();
    let groups = Priority::ALL
        .into_iter()
        .map(|p| (Some(p), format!("{} · {}", p.short(), p.label())))
        .chain([(None, "Other colours".to_string())]);
    for (p, heading) in groups {
        let list: Vec<&Excerpt> = order
            .iter()
            .filter_map(|id| state.find(id))
            .filter(|e| e.priority == p)
            .collect();
        if list.is_empty() {
            continue;
        }
        let colour = p.map_or("default", priority_colour);
        items.push(Item::Block(block(
            "heading_2",
            plain_text(&heading, colour, false, false),
            "default",
        )));
        for e in list {
            if let Some(q) = quote(e) {
                items.push(Item::Block(q));
            }
            let what = match e.style {
                Style::Highlight => String::new(),
                s => format!("{} · ", s.label()),
            };
            items.push(Item::Block(caption(&format!("{what}{}", e.page_summary()))));
            for img in &e.images {
                items.push(Item::Picture {
                    path: image_dir.join(img),
                    caption: String::new(),
                });
            }
            if let Some(pic) = e.diagram.as_ref().and_then(|d| d.preview.as_ref()) {
                items.push(Item::Picture {
                    path: image_dir.join(pic),
                    caption: "Diagram".into(),
                });
            }
            items.extend(note_blocks(&e.note).into_iter().map(Item::Block));
            items.extend(e.links.iter().map(|l| Item::Block(link_line(l))));
            items.push(Item::Block(
                json!({"object": "block", "type": "divider", "divider": {}}),
            ));
        }
    }

    let mut texts: Vec<_> = state
        .marks
        .iter()
        .filter(|m| m.text().is_some_and(|t| !t.trim().is_empty()))
        .collect();
    texts.sort_by_key(|m| m.page);
    if !texts.is_empty() {
        items.push(Item::Block(block(
            "heading_2",
            plain_text("Text boxes and sticky notes", "default", false, false),
            "default",
        )));
        for m in texts {
            let kind = match m.kind {
                MarkKind::Sticky { .. } => "Sticky note",
                _ => "Text box",
            };
            items.push(Item::Block(caption(&format!(
                "{kind} · Page {}",
                m.page + 1
            ))));
            items.extend(
                note_blocks(m.text().unwrap_or(""))
                    .into_iter()
                    .map(Item::Block),
            );
        }
    }

    let pages = marked_pages(state);
    if !pages.is_empty() {
        items.push(Item::Block(block(
            "heading_2",
            plain_text("Marked pages", "default", false, false),
            "default",
        )));
        items.extend(pages.into_iter().map(Item::PageShot));
    }
    if items.len() == 1 {
        items.push(Item::Block(caption("No highlights yet.")));
    }
    items
}

/// Pages with any highlight or mark on them (zero-based, in order).
pub fn marked_pages(state: &DocState) -> Vec<usize> {
    let mut pages: BTreeSet<usize> = state
        .excerpts
        .iter()
        .flat_map(|e| e.segments.iter().map(|s| s.page))
        .collect();
    pages.extend(state.marks.iter().map(|m| m.page));
    pages.into_iter().collect()
}

// ----- talking to Notion ----------------------------------------------------

/// A signed-in connection to Notion's API.
pub struct Api {
    agent: ureq::Agent,
    token: String,
    base: String,
}

impl Api {
    pub fn new(token: &str) -> Api {
        // ring's provider is marked deprecated only for lacking post-quantum
        // key exchange; it is fine here and needs no cmake/nasm on Windows.
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::Rustls)
            .unversioned_rustls_crypto_provider(provider)
            .build();
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .tls_config(tls)
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(90)))
            .build()
            .into();
        Api {
            agent,
            token: token.trim().to_string(),
            // Lets tests talk to a stand-in server.
            base: std::env::var("MARKITPDF_NOTION_API")
                .unwrap_or_else(|_| "https://api.notion.com".into()),
        }
    }

    /// Sends a request, waiting and trying again when Notion asks to slow down.
    fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value> {
        let url = format!("{}{path}", self.base);
        for attempt in 0..6 {
            let auth = format!("Bearer {}", self.token);
            let mut resp = match (method, body) {
                ("GET", _) => self
                    .agent
                    .get(&url)
                    .header("Authorization", &auth)
                    .header("Notion-Version", NOTION_VERSION)
                    .call()?,
                (m, b) => {
                    let req = match m {
                        "PATCH" => self.agent.patch(&url),
                        _ => self.agent.post(&url),
                    }
                    .header("Authorization", &auth)
                    .header("Notion-Version", NOTION_VERSION);
                    req.send_json(b.cloned().unwrap_or_else(|| json!({})))?
                }
            };
            let status = resp.status().as_u16();
            if status == 429 || status >= 500 && attempt < 3 {
                let wait = resp
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or(1 << attempt);
                std::thread::sleep(Duration::from_secs(wait.min(30)));
                continue;
            }
            let value: Value = resp.body_mut().read_json().unwrap_or_else(|_| json!({}));
            if !(200..300).contains(&status) {
                return Err(api_error(status, &value));
            }
            return Ok(value);
        }
        bail!("Notion is busy, try again in a minute")
    }

    /// The pages this connection can see, for choosing where notes go.
    pub fn pages(&self) -> Result<Vec<Target>> {
        let found = self.call(
            "POST",
            "/v1/search",
            Some(&json!({
                "filter": { "property": "object", "value": "page" },
                "sort": { "direction": "descending", "timestamp": "last_edited_time" },
                "page_size": 100,
            })),
        )?;
        let list = found["results"].as_array().cloned().unwrap_or_default();
        Ok(list
            .iter()
            .filter(|p| {
                p["parent"]["type"] != "database_id" && p["parent"]["type"] != "data_source_id"
            })
            .filter_map(|p| {
                Some(Target {
                    id: p["id"].as_str()?.to_string(),
                    title: page_title(p),
                })
            })
            .collect())
    }

    /// A page by id, to check it can be reached.
    pub fn page(&self, id: &str) -> Result<Target> {
        let p = self.call("GET", &format!("/v1/pages/{id}"), None)?;
        Ok(Target {
            id: p["id"].as_str().unwrap_or(id).to_string(),
            title: page_title(&p),
        })
    }

    /// Uploads a picture; returns the upload's id, to put in an image block.
    pub fn upload(&self, name: &str, mime: &str, bytes: &[u8]) -> Result<String> {
        let made = self.call(
            "POST",
            "/v1/file_uploads",
            Some(&json!({ "filename": name, "content_type": mime })),
        )?;
        let id = made["id"]
            .as_str()
            .ok_or_else(|| anyhow!("Notion didn't start the upload"))?
            .to_string();
        let boundary = format!("markitpdf-{}", uuid::Uuid::new_v4().simple());
        let mut body = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\n\
             Content-Type: {mime}\r\n\r\n"
        )
        .into_bytes();
        body.extend_from_slice(bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        for attempt in 0..4 {
            let mut resp = self
                .agent
                .post(format!("{}/v1/file_uploads/{id}/send", self.base))
                .header("Authorization", format!("Bearer {}", self.token))
                .header("Notion-Version", NOTION_VERSION)
                .header(
                    "Content-Type",
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .send(&body[..])?;
            let status = resp.status().as_u16();
            if status == 429 && attempt < 3 {
                std::thread::sleep(Duration::from_secs(1 << attempt));
                continue;
            }
            let value: Value = resp.body_mut().read_json().unwrap_or_else(|_| json!({}));
            if !(200..300).contains(&status) {
                return Err(api_error(status, &value));
            }
            return Ok(id);
        }
        bail!("Notion is busy, try again in a minute")
    }
}

fn api_error(status: u16, value: &Value) -> anyhow::Error {
    let msg = value["message"].as_str().unwrap_or("no details");
    match status {
        401 => anyhow!("Notion didn't accept the secret: check it in Notion settings"),
        404 if msg.contains("shared") || msg.contains("Could not find") => anyhow!(
            "Notion can't see that page: in Notion, open it, then ••• → Connections → add your MarkitPDF connection"
        ),
        _ => anyhow!("Notion said: {msg} ({status})"),
    }
}

/// A page's title, from whichever property is the title.
fn page_title(p: &Value) -> String {
    let title = p["properties"]
        .as_object()
        .and_then(|props| props.values().find(|v| v["type"] == "title"))
        .and_then(|t| t["title"].as_array())
        .map(|parts| {
            parts
                .iter()
                .filter_map(|r| r["plain_text"].as_str())
                .collect::<String>()
        })
        .unwrap_or_default();
    if title.trim().is_empty() {
        "Untitled".into()
    } else {
        title
    }
}

// ----- sending, in the background ---------------------------------------------

/// What to send.
pub struct Job {
    pub token: String,
    pub parent: String,
    /// The page made last time for this PDF, moved to the trash.
    pub old_page: Option<String>,
    pub title: String,
    pub state: DocState,
    pub image_dir: PathBuf,
    /// The PDF itself, to draw the marked pages.
    pub pdf: Vec<u8>,
    pub sent_on: String,
}

/// News from a send under way.
pub enum Progress {
    Step(String),
    /// The new page's id and link.
    Done(Result<(String, String)>),
}

/// Starts sending; progress comes on the returned channel.
pub fn start(job: Job, ctx: eframe::egui::Context) -> mpsc::Receiver<Progress> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let step = |s: String| {
            let _ = tx.send(Progress::Step(s));
            ctx.request_repaint();
        };
        let result = send(&job, &step);
        let _ = tx.send(Progress::Done(result));
        ctx.request_repaint();
    });
    rx
}

fn send(job: &Job, step: &dyn Fn(String)) -> Result<(String, String)> {
    let api = Api::new(&job.token);
    let items = page_items(&job.state, &job.image_dir, &job.sent_on);
    let total = items
        .iter()
        .filter(|i| !matches!(i, Item::Block(_)))
        .count();

    // Marked pages are drawn from a copy of the PDF with the marks in it.
    let marked = if items.iter().any(|i| matches!(i, Item::PageShot(_))) {
        step("Drawing the marked pages…".into());
        let bytes = crate::export_pdf::with_marks(&job.pdf, &job.state)
            .context("Couldn't draw the marked pages")?;
        Some(crate::pdf::PdfDoc::open(bytes)?)
    } else {
        None
    };

    let mut blocks = Vec::new();
    let mut done = 0;
    for item in items {
        let (id, caption) = match item {
            Item::Block(b) => {
                blocks.push(b);
                continue;
            }
            Item::Picture { path, caption } => {
                done += 1;
                step(format!("Uploading pictures {done}/{total}…"));
                let Ok(bytes) = std::fs::read(&path) else {
                    continue;
                };
                let name = path
                    .file_name()
                    .map_or("picture.png".into(), |n| n.to_string_lossy().into_owned());
                (api.upload(&name, "image/png", &bytes)?, caption)
            }
            Item::PageShot(page) => {
                done += 1;
                step(format!("Uploading pictures {done}/{total}…"));
                let Some(doc) = &marked else { continue };
                let (w, h, rgba) = doc.render(page, PAGE_SHOT_WIDTH)?;
                let jpeg = to_jpeg(w, h, rgba)?;
                (
                    api.upload(&format!("page-{}.jpg", page + 1), "image/jpeg", &jpeg)?,
                    format!("Page {}", page + 1),
                )
            }
        };
        let mut image = json!({
            "object": "block",
            "type": "image",
            "image": { "type": "file_upload", "file_upload": { "id": id } },
        });
        if !caption.is_empty() {
            image["image"]["caption"] = Value::Array(plain_text(&caption, "default", false, false));
        }
        blocks.push(image);
    }

    if let Some(old) = &job.old_page {
        // Gone already or not reachable: a new page is made all the same.
        let _ = api.call(
            "PATCH",
            &format!("/v1/pages/{old}"),
            Some(&json!({ "in_trash": true })),
        );
    }
    step("Making the Notion page…".into());
    let mut chunks = blocks.chunks(CHUNK);
    let first = chunks.next().unwrap_or(&[]);
    let page = api.call(
        "POST",
        "/v1/pages",
        Some(&json!({
            "parent": { "type": "page_id", "page_id": job.parent },
            "icon": { "type": "emoji", "emoji": "📕" },
            "properties": {
                "title": { "title": [ { "type": "text", "text": { "content": job.title } } ] }
            },
            "children": first,
        })),
    )?;
    let id = page["id"]
        .as_str()
        .ok_or_else(|| anyhow!("Notion didn't make the page"))?
        .to_string();
    for chunk in chunks {
        api.call(
            "PATCH",
            &format!("/v1/blocks/{id}/children"),
            Some(&json!({ "children": chunk })),
        )?;
    }
    let url = page["url"]
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| format!("https://www.notion.so/{}", id.replace('-', "")));
    Ok((id, url))
}

fn to_jpeg(w: u32, h: u32, rgba: Vec<u8>) -> Result<Vec<u8>> {
    let img = image::RgbaImage::from_raw(w, h, rgba).ok_or_else(|| anyhow!("bad page picture"))?;
    let rgb = image::DynamicImage::ImageRgba8(img).to_rgb8();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85).encode_image(&rgb)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_formatting_becomes_blocks() {
        let blocks = note_blocks(
            "# Big idea\nsome **bold** and *it* and ==hl==\n• one\n2. two\n\n#### aside",
        );
        let kinds: Vec<&str> = blocks.iter().map(|b| b["type"].as_str().unwrap()).collect();
        assert_eq!(
            kinds,
            [
                "heading_1",
                "paragraph",
                "bulleted_list_item",
                "numbered_list_item",
                "paragraph"
            ]
        );
        let rt = blocks[1]["paragraph"]["rich_text"].as_array().unwrap();
        let parts: Vec<(&str, bool, bool, &str)> = rt
            .iter()
            .map(|r| {
                (
                    r["text"]["content"].as_str().unwrap(),
                    r["annotations"]["bold"].as_bool().unwrap(),
                    r["annotations"]["italic"].as_bool().unwrap(),
                    r["annotations"]["color"].as_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            parts,
            [
                ("some ", false, false, "default"),
                ("bold", true, false, "default"),
                (" and ", false, false, "default"),
                ("it", false, true, "default"),
                (" and ", false, false, "default"),
                ("hl", false, false, "yellow_background"),
            ]
        );
        // No marks left anywhere.
        let all = serde_json::to_string(&blocks).unwrap();
        assert!(!all.contains("**") && !all.contains("==") && !all.contains("• "));
        assert_eq!(blocks[4]["paragraph"]["color"], "gray");
    }

    #[test]
    fn long_text_is_split() {
        let long = "a".repeat(4500);
        let b = note_blocks(&long);
        assert_eq!(b[0]["paragraph"]["rich_text"].as_array().unwrap().len(), 3);
    }

    #[cfg(unix)]
    #[test]
    fn secret_file_is_private() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notion.json");
        std::fs::write(&path, "{}").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let c = Config {
            token: "ntn_secret".into(),
            ..Default::default()
        };
        c.save(dir.path()).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert_eq!(Config::load(dir.path()).token, "ntn_secret");
    }

    #[test]
    fn links_give_page_ids() {
        let id = "1a2b3c4d5e6f708192a3b4c5d6e7f809";
        assert_eq!(
            page_id_from(&format!("https://www.notion.so/me/My-Reading-{id}?pvs=4")).as_deref(),
            Some(id)
        );
        assert_eq!(
            page_id_from("1a2b3c4d-5e6f-7081-92a3-b4c5d6e7f809").as_deref(),
            Some(id)
        );
        assert_eq!(page_id_from("hello"), None);
    }

    #[test]
    fn colours_map_to_notion_names() {
        assert_eq!(colour_name([230, 40, 40]), "red");
        assert_eq!(colour_name([40, 90, 220]), "blue");
        assert_eq!(colour_name([250, 220, 60]), "yellow");
        assert_eq!(colour_name([128, 128, 128]), "gray");
        assert_eq!(colour_name([60, 180, 80]), "green");
    }

    /// Requests seen by the stand-in: "METHOD /path" and the body.
    type Log = std::sync::Arc<std::sync::Mutex<Vec<(String, Vec<u8>)>>>;

    /// A tiny stand-in for Notion's API: records each request, answers OK.
    fn stand_in() -> (String, Log) {
        use std::io::{BufRead, BufReader, Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = log.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let mut len = 0;
                loop {
                    let mut h = String::new();
                    reader.read_line(&mut h).unwrap();
                    if h.trim().is_empty() {
                        break;
                    }
                    if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; len];
                reader.read_exact(&mut body).unwrap();
                let req = line
                    .split_whitespace()
                    .take(2)
                    .collect::<Vec<_>>()
                    .join(" ");
                let reply = if req.starts_with("POST /v1/file_uploads/") {
                    json!({"status": "uploaded"})
                } else if req == "POST /v1/file_uploads" {
                    json!({"id": format!("up{}", seen.lock().unwrap().len())})
                } else {
                    json!({"id": "page-1", "url": "https://www.notion.so/page1"})
                };
                seen.lock().unwrap().push((req, body));
                let text = reply.to_string();
                let mut out = stream;
                let _ = write!(
                    out,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
                    text.len()
                );
            }
        });
        (base, log)
    }

    #[test]
    fn sends_a_whole_page() {
        use crate::model::{Ink, Mark, PageRect, Segment};
        if let Err(err) = crate::pdf::pdfium() {
            assert!(
                std::env::var("MARKITPDF_REQUIRE_PDFIUM").is_err(),
                "{err:#}"
            );
            return;
        }
        let (base, log) = stand_in();
        // SAFETY: only this test reads the variable.
        unsafe { std::env::set_var("MARKITPDF_NOTION_API", &base) };
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("shot.png"), b"png bytes").unwrap();
        let mut state = DocState::new();
        for k in 0..60 {
            let seg = Segment {
                id: format!("s{k}"),
                page: k % 2,
                text: format!("quoted words {k}"),
                char_start: k * 10,
                char_end: k * 10 + 5,
                rects: vec![PageRect {
                    x: 72.0,
                    y: 100.0 + k as f32 * 8.0,
                    w: 100.0,
                    h: 8.0,
                }],
                created_at: "t".into(),
            };
            let id = state.add_highlight(
                seg,
                Ink::Priority(Priority::P1),
                Style::Highlight,
                None,
                "t",
            );
            let e = state.find_mut(&id).unwrap();
            e.note = "**Key** point\n• first".into();
            if k == 0 {
                e.images.push("shot.png".into());
            }
        }
        state.marks.push(Mark {
            id: "m".into(),
            page: 0,
            colour: [0, 0, 0],
            kind: MarkKind::Sticky {
                x: 10.0,
                y: 10.0,
                text: "# Remember".into(),
                font: Default::default(),
                font_size: 14.0,
            },
            created_at: "t".into(),
        });
        let job = Job {
            token: "ntn_test".into(),
            parent: "parent-id".into(),
            old_page: Some("old-page".into()),
            title: "Sample".into(),
            state,
            image_dir: dir.path().to_path_buf(),
            pdf: std::fs::read(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/sample.pdf"
            ))
            .unwrap(),
            sent_on: "today".into(),
        };
        let (id, url) = send(&job, &|_| {}).unwrap();
        assert_eq!(
            (id.as_str(), url.as_str()),
            ("page-1", "https://www.notion.so/page1")
        );
        let log = log.lock().unwrap();
        let reqs: Vec<&str> = log.iter().map(|(r, _)| r.as_str()).collect();
        // A screenshot and two marked pages, each made then sent.
        assert_eq!(
            reqs.iter()
                .filter(|r| **r == "POST /v1/file_uploads")
                .count(),
            3
        );
        assert!(reqs.contains(&"PATCH /v1/pages/old-page"));
        let (_, page) = log.iter().find(|(r, _)| r == "POST /v1/pages").unwrap();
        let page: Value = serde_json::from_slice(page).unwrap();
        assert_eq!(page["parent"]["page_id"], "parent-id");
        assert_eq!(page["children"].as_array().unwrap().len(), CHUNK);
        // The rest goes in further batches.
        assert!(reqs.contains(&"PATCH /v1/blocks/page-1/children"));
        let all: Vec<Value> = log
            .iter()
            .filter(|(r, _)| r.starts_with("PATCH /v1/blocks") || r == "POST /v1/pages")
            .flat_map(|(_, b)| {
                serde_json::from_slice::<Value>(b).unwrap()["children"]
                    .as_array()
                    .unwrap()
                    .clone()
            })
            .collect();
        let images = all.iter().filter(|b| b["type"] == "image").count();
        assert_eq!(images, 3);
        assert!(all.iter().any(|b| b["type"] == "quote"));
        assert!(all.iter().any(|b| b["type"] == "heading_1"));
        let text = serde_json::to_string(&all).unwrap();
        assert!(!text.contains("**") && !text.contains("• "));
    }
}

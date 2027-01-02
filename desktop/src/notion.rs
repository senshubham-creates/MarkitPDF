//! Sends a PDF's notes to Notion as one page: highlights as coloured
//! quotes, notes with their formatting (headings, bold, lists…), screenshots
//! and diagrams as pictures, text boxes and sticky notes, and a picture of
//! every marked page.
//!
//! Everyone connects their own Notion: they make a token there and paste it
//! once. Notes go in as pages inside a private "MarkitPDF notes" page that the
//! app makes, or inside a page they choose. An internal connection's token
//! works too, with a page shared with it. No token is ever built into the app.
//! Sending the same PDF again makes a fresh page, then moves the last one to
//! Notion's trash, so the page always matches.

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
/// Where a personal token is made.
pub const TOKENS_URL: &str = "https://www.notion.so/developers/tokens";
/// The private page made for notes when no other page is chosen.
pub const HOME_TITLE: &str = "MarkitPDF notes";
/// Start of the message when the token is wrong, revoked or out of date.
pub const BAD_TOKEN: &str = "Notion didn't accept the token";
/// Largest picture sent as it is: free Notion workspaces take 5 MiB a file.
const PICTURE_LIMIT: usize = 5 * 1024 * 1024;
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
    /// This person's own token ("ntn_…"). Kept in the system's password store
    /// (see [`crate::secret`]) and only here in the file where there is none.
    /// Empty until [`Config::unlock`] has read it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub token: String,
    /// The token is in the password store.
    pub stored: bool,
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
        let mut config: Config = std::fs::read(Self::path(root))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        // Earlier versions kept the token in the file: it moves now.
        if !config.token.is_empty() && config.store_token() {
            let _ = config.save(root);
        }
        config
    }

    /// Takes a new token.
    pub fn set_token(&mut self, token: &str) {
        self.token = token.to_string();
        self.stored = false;
        self.store_token();
    }

    /// Puts the token in the system's password store. Returns whether it is
    /// there now.
    fn store_token(&mut self) -> bool {
        self.stored = crate::secret::set(&self.token).is_ok();
        self.stored
    }

    /// Reads the token when it is needed, as the system may ask you first.
    pub fn unlock(&mut self) -> Result<()> {
        if self.token.is_empty() && self.stored {
            self.token = crate::secret::get()
                .map_err(|e| anyhow!("Your Notion token couldn't be read: {e:#}"))?;
        }
        Ok(())
    }

    /// Forgets the connection, the stored token too.
    pub fn disconnect(&mut self) -> Result<()> {
        if self.stored {
            crate::secret::remove()?;
        }
        *self = Config::default();
        Ok(())
    }

    /// Saves the settings. The file may hold the token, so only you can read
    /// it (0600 on Mac and Linux; on Windows the app's data folder is already
    /// private to your account).
    pub fn save(&self, root: &Path) -> Result<()> {
        use std::io::Write as _;
        let mut config = self.clone();
        if config.stored {
            config.token.clear();
        }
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
        file.write_all(&serde_json::to_vec_pretty(&config)?)?;
        Ok(())
    }

    pub fn ready(&self) -> bool {
        self.connected() && self.parent.is_some()
    }

    /// Whether there is a token, read yet or not.
    pub fn connected(&self) -> bool {
        self.stored || !self.token.trim().is_empty()
    }
}

/// A page id from a Notion link or a bare id ("…-1a2b3c…" with 32 hex digits).
pub fn page_id_from(link: &str) -> Option<String> {
    // A page opened from a database view is in "?p=", not in the path.
    if let Some((_, query)) = link.split_once('?')
        && let Some(id) = query
            .split(['&', '#'])
            .find_map(|q| q.strip_prefix("p="))
            .and_then(page_id_from)
    {
        return Some(id);
    }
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

/// What connecting found.
#[derive(Clone, Debug, PartialEq)]
pub struct Connected {
    /// The pages notes can go into.
    pub pages: Vec<Target>,
    /// The one to use, unless the person must pick.
    pub home: Option<Target>,
}

/// A signed-in connection to Notion's API.
pub struct Api {
    agent: ureq::Agent,
    token: String,
    base: String,
}

/// For requests over HTTPS, each given up after `timeout`.
pub fn https_agent(timeout: Duration) -> ureq::Agent {
    // ring's provider is marked deprecated only for lacking post-quantum
    // key exchange; it is fine here and needs no cmake/nasm on Windows.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .unversioned_rustls_crypto_provider(provider)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .http_status_as_error(false)
        .timeout_global(Some(timeout))
        .build()
        .into()
}

impl Api {
    pub fn new(token: &str) -> Api {
        let agent = https_agent(Duration::from_secs(90));
        Api {
            agent,
            token: token.trim().to_string(),
            // Tests talk to a stand-in server; the app itself never sends
            // the token anywhere else.
            #[cfg(test)]
            base: std::env::var("MARKITPDF_NOTION_API")
                .unwrap_or_else(|_| "https://api.notion.com".into()),
            #[cfg(not(test))]
            base: "https://api.notion.com".into(),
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

    /// Checks the token and finds where notes will go: the page linked to, else
    /// the "MarkitPDF notes" page, made now if it isn't there yet.
    pub fn connect(&self, link: &str) -> Result<Connected> {
        let link = link.trim();
        if !link.is_empty() {
            let id = page_id_from(link)
                .ok_or_else(|| anyhow!("That isn't a link to a Notion page: copy it again"))?;
            let page = self.page(&id)?;
            return Ok(Connected {
                pages: vec![page.clone()],
                home: Some(page),
            });
        }
        // An internal connection belongs to the workspace, not to a person, so
        // it can't make a private page: its person picks a shared one.
        let me = self.call("GET", "/v1/users/me", None)?;
        let internal = me["bot"]["owner"]["type"] == "workspace";
        let mut pages = self.pages()?;
        if internal {
            if pages.is_empty() {
                bail!(
                    "This connection can't see any page yet: in Notion, open a page, then ••• → Connections → add it, and press Connect again"
                );
            }
            return Ok(Connected { pages, home: None });
        }
        let home = match pages.iter().find(|p| p.title == HOME_TITLE) {
            Some(p) => p.clone(),
            None => match self.make_home() {
                Ok(p) => {
                    pages.insert(0, p.clone());
                    p
                }
                // Not allowed here, but there are pages to pick from.
                Err(_) if !pages.is_empty() => return Ok(Connected { pages, home: None }),
                Err(e) => return Err(e),
            },
        };
        Ok(Connected {
            pages,
            home: Some(home),
        })
    }

    /// Makes the private page that notes go into.
    fn make_home(&self) -> Result<Target> {
        let made = self.call(
            "POST",
            "/v1/pages",
            Some(&json!({
                "parent": { "type": "workspace", "workspace": true },
                "icon": { "type": "emoji", "emoji": "📚" },
                "properties": {
                    "title": { "title": [ { "type": "text", "text": { "content": HOME_TITLE } } ] }
                },
            })),
        )?;
        Ok(Target {
            id: made["id"]
                .as_str()
                .ok_or_else(|| anyhow!("Notion didn't make the page"))?
                .to_string(),
            title: HOME_TITLE.into(),
        })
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
        401 => anyhow!("{BAD_TOKEN}: it may be mistyped or out of date, so make a new one"),
        404 if msg.contains("shared") || msg.contains("Could not find") => anyhow!(
            "Notion can't open that page: check that the link is to a page (not a database) of the same account"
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
                let (name, mime, bytes) = fit_picture(name, bytes);
                (api.upload(&name, mime, &bytes)?, caption)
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

    step("Making the Notion page…".into());
    make_page(
        &api,
        &job.parent,
        &job.title,
        &blocks,
        job.old_page.as_deref(),
    )
}

/// Makes the page, and then trashes the one it replaces.
fn make_page(
    api: &Api,
    parent: &str,
    title: &str,
    blocks: &[Value],
    old_page: Option<&str>,
) -> Result<(String, String)> {
    let mut chunks = blocks.chunks(CHUNK);
    let first = chunks.next().unwrap_or(&[]);
    let page = api.call(
        "POST",
        "/v1/pages",
        Some(&json!({
            "parent": { "type": "page_id", "page_id": parent },
            "icon": { "type": "emoji", "emoji": "📕" },
            "properties": {
                "title": { "title": [ { "type": "text", "text": { "content": title } } ] }
            },
            "children": first,
        })),
    )?;
    let id = page["id"]
        .as_str()
        .ok_or_else(|| anyhow!("Notion didn't make the page"))?
        .to_string();
    let trash = |id: &str| {
        api.call(
            "PATCH",
            &format!("/v1/pages/{id}"),
            Some(&json!({ "in_trash": true })),
        )
    };
    for chunk in chunks {
        let added = api.call(
            "PATCH",
            &format!("/v1/blocks/{id}/children"),
            Some(&json!({ "children": chunk })),
        );
        if let Err(e) = added {
            // Don't leave half a page behind; the last one is still there.
            let _ = trash(&id);
            return Err(e);
        }
    }
    // Only now that the new page is whole does the last one go.
    if let Some(old) = old_page {
        // Gone already or not reachable: that's fine.
        let _ = trash(old);
    }
    let url = page["url"]
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| format!("https://www.notion.so/{}", id.replace('-', "")));
    Ok((id, url))
}

/// A picture ready to upload: as it is, or as a JPEG if it is too big a PNG.
fn fit_picture(name: String, bytes: Vec<u8>) -> (String, &'static str, Vec<u8>) {
    if bytes.len() > PICTURE_LIMIT
        && let Ok(img) = image::load_from_memory(&bytes)
    {
        let img = img.to_rgba8();
        if let Ok(jpeg) = to_jpeg(img.width(), img.height(), img.into_raw()) {
            let stem = name.trim_end_matches(".png");
            return (format!("{stem}.jpg"), "image/jpeg", jpeg);
        }
    }
    (name, "image/png", bytes)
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
        let view = "ffffffffffffffffffffffffffffffff";
        assert_eq!(
            page_id_from(&format!(
                "https://www.notion.so/me/{view}?v={view}&p={id}&pm=s"
            ))
            .as_deref(),
            Some(id)
        );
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
    /// `owner` is who the token belongs to; `found` is what search returns;
    /// `fail` is a request it refuses.
    fn stand_in_with(owner: &str, found: Value, fail: &'static str) -> (String, Log) {
        let me = json!({"bot": {"owner": {"type": owner}}});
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
                let status = if req == fail { "400 Bad" } else { "200 OK" };
                let reply = if req == "GET /v1/users/me" {
                    me.clone()
                } else if req == "POST /v1/search" {
                    json!({"results": found})
                } else if req.starts_with("POST /v1/file_uploads/") {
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
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
                    text.len()
                );
            }
        });
        (base, log)
    }

    fn api_at(base: &str) -> Api {
        let mut api = Api::new("ntn_test");
        api.base = base.into();
        api
    }

    fn found(title: &str) -> Value {
        json!([{"id": "found-1", "parent": {"type": "workspace"}, "properties": {
            "title": {"type": "title", "title": [{"plain_text": title}]}}}])
    }

    #[test]
    fn a_personal_token_gets_its_own_private_page() {
        let (base, log) = stand_in_with("user", found("Recipes"), "");
        let c = api_at(&base).connect("").unwrap();
        assert_eq!(c.home.unwrap().id, "page-1");
        assert_eq!(c.pages.len(), 2);
        let log = log.lock().unwrap();
        let (_, made) = log.iter().find(|(r, _)| r == "POST /v1/pages").unwrap();
        let made: Value = serde_json::from_slice(made).unwrap();
        assert_eq!(made["parent"]["workspace"], true);

        // The next time, that page is found and used again.
        let (base, log) = stand_in_with("user", found(HOME_TITLE), "");
        let c = api_at(&base).connect("").unwrap();
        assert_eq!(c.home.unwrap().id, "found-1");
        assert!(
            !log.lock()
                .unwrap()
                .iter()
                .any(|(r, _)| r == "POST /v1/pages")
        );
    }

    #[test]
    fn an_internal_connection_picks_a_shared_page() {
        let (base, _) = stand_in_with("workspace", found("Recipes"), "");
        let c = api_at(&base).connect("").unwrap();
        assert_eq!((c.home, c.pages.len()), (None, 1));
        // A person who may not make a private page picks one too.
        let (base, _) = stand_in_with("user", found("Recipes"), "POST /v1/pages");
        assert_eq!(api_at(&base).connect("").unwrap().home, None);
        let (base, _) = stand_in_with("workspace", json!([]), "");
        let e = api_at(&base).connect("").unwrap_err().to_string();
        assert!(e.contains("Connections"), "{e}");
        assert!(api_at(&base).connect("not a link").is_err());
    }

    #[test]
    fn a_failed_send_keeps_the_last_page() {
        let (base, log) = stand_in_with("user", json!([]), "PATCH /v1/blocks/page-1/children");
        let note = "line\n".repeat(150);
        let mut state = DocState::new();
        state.marks.push(crate::model::Mark {
            id: "m".into(),
            page: 0,
            colour: [0, 0, 0],
            kind: MarkKind::Sticky {
                x: 10.0,
                y: 10.0,
                text: note,
                font: Default::default(),
                font_size: 14.0,
            },
            created_at: "t".into(),
        });
        let blocks: Vec<Value> = page_items(&state, Path::new(""), "today")
            .into_iter()
            .filter_map(|i| match i {
                Item::Block(b) => Some(b),
                _ => None,
            })
            .collect();
        assert!(make_page(&api_at(&base), "parent", "T", &blocks, Some("old-page")).is_err());
        let log = log.lock().unwrap();
        assert!(!log.iter().any(|(r, _)| r.ends_with("old-page")));
        assert!(log.iter().any(|(r, _)| r == "PATCH /v1/pages/page-1"));
    }

    #[test]
    fn big_pictures_are_made_to_fit() {
        // Noise, so that the PNG can't be squeezed.
        let mut x = 1u32;
        let noise = image::RgbaImage::from_fn(1400, 1400, |_, _| {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            let [a, b, c, _] = x.to_be_bytes();
            image::Rgba([a, b, c, 255])
        });
        let mut png = std::io::Cursor::new(Vec::new());
        noise.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let png = png.into_inner();
        assert!(png.len() > PICTURE_LIMIT);
        let (name, mime, bytes) = fit_picture("shot.png".into(), png);
        assert_eq!((name.as_str(), mime), ("shot.jpg", "image/jpeg"));
        assert!(bytes.len() < PICTURE_LIMIT);
        assert_eq!(fit_picture("a.png".into(), vec![1]).1, "image/png");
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
        let (base, log) = stand_in_with("user", json!([]), "");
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
        // The last page goes only once the new one is whole.
        assert_eq!(reqs.last(), Some(&"PATCH /v1/pages/old-page"));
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

//! Keeping notes the same on every computer, through a folder that your own
//! cloud app (Google Drive, OneDrive, iCloud Drive…) already copies between
//! them. No account and no server of ours.
//!
//! In that folder each device only ever writes its own files, so the cloud
//! never has two versions of one file to choose between:
//!
//! ```text
//! MarkitPDF/devices/<device>.json          its name and when it last synced
//! MarkitPDF/notes/<pdf>/<device>.json      the notes as that device has them
//! MarkitPDF/notes/<pdf>/images/<name>.png  pictures in the notes
//! MarkitPDF/PDFs/<title>.pdf               the PDFs, if you ask for it
//! ```
//!
//! A notes file holds every highlight, mark and bookmark with the time it
//! last changed, and the removed ones with the time they went. For each of
//! them the newest wins. Settings and the Notion connection stay on the
//! device.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::model::{self, Bookmark, DocState, Excerpt, Mark};
use crate::store::{RecentDoc, Store, write_atomic};

/// A highlight, mark, bookmark or changed PDF bookmark.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Item {
    /// When it last changed (milliseconds since 1970).
    at: i64,
    /// `None` once it was removed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    value: Option<Value>,
}

type Items = BTreeMap<String, Item>;

/// One PDF's notes as one device has them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct NotesFile {
    title: String,
    pages: usize,
    /// The copy of the PDF in the PDFs folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pdf: Option<String>,
    items: Items,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Device {
    pub name: String,
    /// When it last synced (RFC 3339).
    pub synced_at: String,
}

/// What changes in a PDF's notes: each item's key and its new value.
type Changes = Vec<(String, Option<Value>)>;

/// News for one PDF's notes, to be put in place where nothing else is
/// changing them (the app's own thread).
pub struct Update {
    pub doc_id: String,
    /// The notes this was worked out from. If they have changed since, it
    /// has to be worked out again.
    pub before: DocState,
    changes: Changes,
    file: NotesFile,
}

impl Update {
    /// Whether it changes the notes (else it is only this device's record).
    pub fn is_news(&self) -> bool {
        !self.changes.is_empty()
    }

    pub fn apply(&self, state: &mut DocState) {
        for (key, value) in &self.changes {
            set(state, key, value.as_ref());
        }
    }

    /// Notes what this device now has, so that the next sync can tell what
    /// was changed here.
    pub fn done(&self, store: &Store) -> Result<()> {
        let dir = store.root().join("sync");
        fs::create_dir_all(&dir).with_context(|| format!("could not create {}", dir.display()))?;
        write_json(&dir.join(format!("{}.json", self.doc_id)), &self.file)
    }
}

pub struct Report {
    pub updates: Vec<Update>,
    /// PDFs in the folder that this device hasn't opened.
    pub pdfs: Vec<RecentDoc>,
    /// Every device, this one first.
    pub devices: Vec<Device>,
}

/// Compares this device's notes with the other devices' and writes its own
/// to the folder. `known` are the PDFs opened here.
pub fn run(store: &Store, folder: &Path, known: &[RecentDoc], copy_pdfs: bool) -> Result<Report> {
    anyhow::ensure!(
        folder.is_dir(),
        "the sync folder isn't there: {}",
        folder.display()
    );
    let base = inside(folder);
    let device = device_id(store)?;
    let notes = base.join("notes");
    fs::create_dir_all(&notes).with_context(|| format!("could not create {}", notes.display()))?;

    let mut ids: BTreeSet<String> = store.doc_ids().into_iter().collect();
    ids.extend(names(&notes).into_iter().filter(|n| is_doc_id(n)));
    let mut updates = Vec::new();
    let mut pdfs = Vec::new();
    for id in ids {
        let known_doc = known.iter().find(|r| r.doc_id == id);
        let dir = notes.join(&id);
        let (update, others) = compare(store, &dir, &device, &id);
        let mut file = update.file.clone();
        if let Some(r) = known_doc {
            file.title = r.title.clone();
            file.pages = r.page_count;
        }
        let named = others.iter().find(|o| !o.title.is_empty());
        if let (true, Some(o)) = (file.title.is_empty(), named) {
            file.title = o.title.clone();
            file.pages = o.pages;
        }
        let pdf_dir = base.join("PDFs");
        file.pdf = std::iter::once(file.pdf.take())
            .chain(others.iter().map(|o| o.pdf.clone()))
            .flatten()
            .find(|n| is_plain_name(n, "pdf") && pdf_dir.join(n).is_file());
        if let (true, None, Some(r)) = (copy_pdfs, &file.pdf, known_doc) {
            file.pdf = copy_pdf(r, &pdf_dir)?;
        }
        // (There is only room for so many. Each is read whole, to see that it
        // is the PDF it is said to be.)
        let room = known.len() + pdfs.len() < crate::store::MAX_RECENT;
        if let (None, Some(name), true) = (known_doc, &file.pdf, room)
            && fs::read(pdf_dir.join(name)).is_ok_and(|b| crate::store::doc_id_for(&b) == id)
        {
            pdfs.push(RecentDoc {
                doc_id: id.clone(),
                title: file.title.clone(),
                path: pdf_dir.join(name),
                opened_at: String::new(),
                last_page: 0,
                page_count: file.pages,
            });
        }
        if file.items.is_empty() && file.pdf.is_none() {
            continue;
        }
        let mut after = update.before.clone();
        update.apply(&mut after);
        share_pictures(&after, &store.image_dir(&id), &dir.join("images"))?;
        let path = dir.join(format!("{device}.json"));
        if read_json::<NotesFile>(&path).as_ref() != Some(&file) {
            fs::create_dir_all(&dir)
                .with_context(|| format!("could not create {}", dir.display()))?;
            write_json(&path, &file)?;
        }
        let update = Update { file, ..update };
        if update.is_news() || read_json(&record(store, &id)).as_ref() != Some(&update.file) {
            updates.push(update);
        }
    }
    Ok(Report {
        updates,
        pdfs,
        devices: devices(&base, &device)?,
    })
}

fn record(store: &Store, doc_id: &str) -> PathBuf {
    store.root().join("sync").join(format!("{doc_id}.json"))
}

/// Puts this device's changes and the other devices' together.
fn compare(store: &Store, dir: &Path, device: &str, id: &str) -> (Update, Vec<NotesFile>) {
    let record: NotesFile = read_json(&record(store, id)).unwrap_or_default();
    // Notes that can't be read aren't notes that were all removed.
    let local = store.read_doc(id);
    let before = match &local {
        Some(state) => state.clone(),
        // (Not the default, which has no version.)
        None => DocState::new(),
    };
    let mut items = match &local {
        Some(state) => with_local(&record.items, state, now_ms()),
        None => record.items.clone(),
    };
    let own = format!("{device}.json");
    let others: Vec<NotesFile> = names(dir)
        .into_iter()
        .filter(|n| *n != own && n.ends_with(".json"))
        .filter_map(|n| read_json(&dir.join(n)))
        .collect();
    for other in &others {
        merge(&mut items, &other.items);
    }
    let update = Update {
        doc_id: id.to_string(),
        changes: changes(&before, &items),
        before,
        file: NotesFile { items, ..record },
    };
    (update, others)
}

/// The record with what was changed on this device since.
fn with_local(record: &Items, state: &DocState, now: i64) -> Items {
    let mut out = record.clone();
    let here = values(state);
    for (key, value) in &here {
        let at = match record.get(key) {
            Some(Item { value: Some(v), .. }) if usual(key, v).as_ref() == Some(value) => continue,
            Some(was) => now.max(was.at + 1),
            None => changed_at(value).unwrap_or(now),
        };
        let value = Some(value.clone());
        out.insert(key.clone(), Item { at, value });
    }
    for (key, was) in record {
        // One this version of the app can't read isn't shown, not removed.
        let shown = was.value.as_ref().is_some_and(|v| usual(key, v).is_some());
        if shown && !here.contains_key(key) {
            let at = now.max(was.at + 1);
            out.insert(key.clone(), Item { at, value: None });
        }
    }
    out
}

/// Takes the other device's items that are newer.
fn merge(items: &mut Items, other: &Items) {
    // (The text settles a tie the same way on every device.)
    let rank = |i: &Item| (i.at, i.value.as_ref().map(Value::to_string));
    for (key, item) in other {
        if items.get(key).is_none_or(|i| rank(item) > rank(i)) {
            items.insert(key.clone(), item.clone());
        }
    }
}

fn changes(before: &DocState, items: &Items) -> Changes {
    let here = values(before);
    items
        .iter()
        .filter_map(|(key, item)| match &item.value {
            Some(v) => {
                let v = usual(key, v)?;
                (here.get(key) != Some(&v)).then(|| (key.clone(), Some(v)))
            }
            None => here.contains_key(key).then(|| (key.clone(), None)),
        })
        .collect()
}

/// Everything in a PDF's notes, by key: a letter for its kind, and its id.
fn values(state: &DocState) -> BTreeMap<String, Value> {
    fn add<T: Serialize>(out: &mut BTreeMap<String, Value>, key: String, item: &T) {
        if let Ok(v) = serde_json::to_value(item) {
            out.insert(key, v);
        }
    }
    let mut out = BTreeMap::new();
    for x in &state.excerpts {
        add(&mut out, format!("x:{}", x.id), x);
    }
    for m in &state.marks {
        add(&mut out, format!("m:{}", m.id), m);
    }
    for b in &state.bookmarks {
        add(&mut out, format!("b:{}", b.id), b);
    }
    for (place, name) in &state.outline_edits {
        add(&mut out, format!("o:{place}"), &[name]);
    }
    out
}

/// The value as this version of the app writes it; `None` if it can't read
/// it, or it isn't what its key says.
fn usual(key: &str, value: &Value) -> Option<Value> {
    fn same<T: Serialize + DeserializeOwned>(v: &Value, id: impl Fn(&T) -> bool) -> Option<Value> {
        let item: T = serde_json::from_value(v.clone()).ok()?;
        id(&item).then(|| serde_json::to_value(&item).ok())?
    }
    let (kind, id) = key.split_once(':')?;
    match kind {
        "x" => {
            let mut x: Excerpt = serde_json::from_value(value.clone()).ok()?;
            if x.id != id || !x.pictures().all(|p| is_plain_name(p, "png")) {
                return None;
            }
            // Only web pages, as when a link is typed.
            x.links.retain(|l| crate::web::is_web(&l.url));
            serde_json::to_value(&x).ok()
        }
        "m" => same::<Mark>(value, |m| m.id == id),
        "b" => same::<Bookmark>(value, |b| b.id == id),
        "o" => same::<[Option<String>; 1]>(value, |_| true),
        _ => None,
    }
}

/// Puts an item in the notes, changes it or takes it out.
fn set(state: &mut DocState, key: &str, value: Option<&Value>) {
    /// New ones go where they belong by age, so that every device shows the
    /// same order.
    fn put<T: DeserializeOwned>(
        list: &mut Vec<T>,
        id: &str,
        value: Option<&Value>,
        id_of: impl Fn(&T) -> &str,
        made: impl Fn(&T) -> &str,
    ) {
        let at = list.iter().position(|i| id_of(i) == id);
        let Some(value) = value else {
            if let Some(at) = at {
                list.remove(at);
            }
            return;
        };
        let Ok(item) = serde_json::from_value::<T>(value.clone()) else {
            return;
        };
        match at {
            Some(at) => list[at] = item,
            None => {
                let after = list.iter().rposition(|i| made(i) <= made(&item));
                list.insert(after.map_or(0, |i| i + 1), item);
            }
        }
    }
    let Some((kind, id)) = key.split_once(':') else {
        return;
    };
    match kind {
        "x" => put(
            &mut state.excerpts,
            id,
            value,
            |x| x.id.as_str(),
            |x| x.created_at.as_str(),
        ),
        "m" => put(
            &mut state.marks,
            id,
            value,
            |m| m.id.as_str(),
            |m| m.created_at.as_str(),
        ),
        "b" => put(
            &mut state.bookmarks,
            id,
            value,
            |b| b.id.as_str(),
            |b| b.created_at.as_str(),
        ),
        "o" => {
            let name = value.map(|v| serde_json::from_value::<[Option<String>; 1]>(v.clone()));
            match name {
                Some(Ok([name])) => {
                    state.outline_edits.insert(id.to_string(), name);
                }
                Some(Err(_)) => {}
                None => {
                    state.outline_edits.remove(id);
                }
            }
        }
        _ => {}
    }
}

/// When an item that was never synced last changed, by its own dates.
fn changed_at(value: &Value) -> Option<i64> {
    let date = value.get("updated_at").or(value.get("created_at"))?;
    date_ms(date.as_str()?)
}

fn date_ms(date: &str) -> Option<i64> {
    let format = &time::format_description::well_known::Rfc3339;
    let t = time::OffsetDateTime::parse(date, format).ok()?;
    Some((t.unix_timestamp_nanos() / 1_000_000) as i64)
}

fn now_ms() -> i64 {
    (time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000) as i64
}

/// Copies pictures whichever way they are missing. One the cloud app hasn't
/// brought yet is picked up by a later sync.
fn share_pictures(state: &DocState, here: &Path, there: &Path) -> Result<()> {
    for name in state.excerpts.iter().flat_map(|x| x.pictures()) {
        if !is_plain_name(name, "png") {
            continue;
        }
        let (a, b) = (here.join(name), there.join(name));
        match (a.is_file(), b.is_file()) {
            (true, false) => copy(&a, &b)?,
            (false, true) => copy(&b, &a)?,
            _ => {}
        }
    }
    Ok(())
}

/// Copies through a temporary name, so that no half a file is ever seen.
fn copy(from: &Path, to: &Path) -> Result<()> {
    let bytes = fs::read(from).with_context(|| format!("could not read {}", from.display()))?;
    if let Some(dir) = to.parent() {
        fs::create_dir_all(dir).with_context(|| format!("could not create {}", dir.display()))?;
    }
    write_atomic(to, &bytes)
}

/// Copies a PDF to the folder and returns the copy's name. `None` if the
/// file is gone or is no longer that PDF.
fn copy_pdf(doc: &RecentDoc, dir: &Path) -> Result<Option<String>> {
    let Ok(bytes) = fs::read(&doc.path) else {
        return Ok(None);
    };
    if crate::store::doc_id_for(&bytes) != doc.doc_id {
        return Ok(None);
    }
    let title: String = doc
        .title
        .chars()
        .map(|c| match c {
            c if c.is_control() => ' ',
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => ' ',
            c => c,
        })
        .take(80)
        .collect();
    let title = title.trim().trim_matches('.').trim();
    // Two PDFs can have one title.
    let name = format!("{title} {}.pdf", &doc.doc_id[..6]);
    let name = name.trim_start().to_string();
    fs::create_dir_all(dir).with_context(|| format!("could not create {}", dir.display()))?;
    write_atomic(&dir.join(&name), &bytes)?;
    Ok(Some(name))
}

/// Notes that this device synced just now, and lists them all.
fn devices(base: &Path, device: &str) -> Result<Vec<Device>> {
    let dir = base.join("devices");
    fs::create_dir_all(&dir).with_context(|| format!("could not create {}", dir.display()))?;
    let me = Device {
        name: this_device().into(),
        synced_at: model::now_string(),
    };
    let own = format!("{device}.json");
    // Not at every sync, which would keep the cloud app busy for nothing.
    let recent = read_json::<Device>(&dir.join(&own))
        .and_then(|d| date_ms(&d.synced_at))
        .is_some_and(|at| (0..10 * 60_000).contains(&(now_ms() - at)));
    if !recent {
        write_json(&dir.join(&own), &me)?;
    }
    let mut others: Vec<Device> = names(&dir)
        .into_iter()
        .filter(|n| *n != own && n.ends_with(".json"))
        .filter_map(|n| read_json(&dir.join(n)))
        .collect();
    others.sort_by(|a, b| b.synced_at.cmp(&a.synced_at));
    others.insert(0, me);
    Ok(others)
}

fn this_device() -> &'static str {
    match std::env::consts::OS {
        "macos" => "Mac",
        "windows" => "Windows PC",
        "android" => "Android phone",
        _ => "Linux computer",
    }
}

/// A name for this device that no other has, made up on the first sync.
fn device_id(store: &Store) -> Result<String> {
    let dir = store.root().join("sync");
    let path = dir.join("device.txt");
    if let Ok(id) = fs::read_to_string(&path)
        && id.len() == 32
        && id.chars().all(|c| c.is_ascii_hexdigit())
    {
        return Ok(id);
    }
    fs::create_dir_all(&dir).with_context(|| format!("could not create {}", dir.display()))?;
    let id = model::new_id();
    write_atomic(&path, id.as_bytes())?;
    Ok(id)
}

/// The MarkitPDF folder in the chosen one, which may be that folder itself.
fn inside(folder: &Path) -> PathBuf {
    if folder.file_name().is_some_and(|n| n == "MarkitPDF") {
        folder.to_path_buf()
    } else {
        folder.join("MarkitPDF")
    }
}

/// Names in a folder (none if it isn't there), in order.
fn names(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .collect();
    out.sort();
    out
}

fn is_doc_id(name: &str) -> bool {
    name.len() == 64 && name.chars().all(|c| c.is_ascii_hexdigit())
}

/// A file name with this ending and no folder in it: names in the folder
/// come from other devices, and must not lead anywhere else.
fn is_plain_name(name: &str, ending: &str) -> bool {
    !name.contains(['/', '\\', ':'])
        && !name.starts_with('.')
        && name
            .rsplit_once('.')
            .is_some_and(|(_, e)| e.eq_ignore_ascii_case(ending))
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    write_atomic(path, &serde_json::to_vec(value)?)
}

/// The cloud folders on this computer, with their names.
pub fn clouds() -> Vec<(String, PathBuf)> {
    let Some(dirs) = directories::UserDirs::new() else {
        return Vec::new();
    };
    clouds_in(dirs.home_dir())
}

fn clouds_in(home: &Path) -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = Vec::new();
    let mut add = |name: &str, path: PathBuf| {
        if path.is_dir() && !out.iter().any(|(_, p)| *p == path) {
            out.push((name.to_string(), path));
        }
    };
    // macOS keeps them all in one place.
    let storage = home.join("Library/CloudStorage");
    for n in names(&storage) {
        let at = storage.join(&n);
        if n.starts_with("GoogleDrive") {
            add("Google Drive", at.join("My Drive"));
        } else if n.starts_with("OneDrive") {
            add("OneDrive", at);
        } else if n.starts_with("Dropbox") {
            add("Dropbox", at);
        }
    }
    add(
        "iCloud Drive",
        home.join("Library/Mobile Documents/com~apple~CloudDocs"),
    );
    if cfg!(windows) {
        for letter in 'D'..='Z' {
            add(
                "Google Drive",
                PathBuf::from(format!("{letter}:\\My Drive")),
            );
        }
        if let Some(p) = std::env::var_os("OneDrive") {
            add("OneDrive", p.into());
        }
    }
    add("Google Drive", home.join("Google Drive/My Drive"));
    add("Google Drive", home.join("My Drive"));
    add("OneDrive", home.join("OneDrive"));
    add("iCloud Drive", home.join("iCloudDrive"));
    add("Dropbox", home.join("Dropbox"));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Ink, MarkKind, PageRect, Segment, Style};

    const DOC: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn note(state: &mut DocState, text: &str) -> String {
        let n = state.excerpts.len() * 10;
        let now = model::now_string();
        let seg = Segment {
            page: 0,
            char_start: n,
            char_end: n + 5,
            id: model::new_id(),
            created_at: now.clone(),
            rects: vec![PageRect {
                x: 10.1,
                y: 20.2,
                w: 30.3,
                h: 40.4,
            }],
            text: text.into(),
        };
        state.add_highlight(seg, Ink::default(), Style::default(), None, &now)
    }

    struct Computer {
        dir: tempfile::TempDir,
        store: Store,
    }

    impl Computer {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let store = Store::at(dir.path()).unwrap();
            Computer { dir, store }
        }

        fn sync(&self, folder: &Path) -> DocState {
            let r = run(&self.store, folder, &[], false).unwrap();
            for u in &r.updates {
                let mut state = self.store.load_doc(&u.doc_id);
                assert_eq!(state, u.before);
                u.apply(&mut state);
                self.store.save_doc(&u.doc_id, &state).unwrap();
                u.done(&self.store).unwrap();
            }
            self.state()
        }

        fn state(&self) -> DocState {
            self.store.load_doc(DOC)
        }

        fn change(&self, f: impl FnOnce(&mut DocState)) {
            let mut s = self.state();
            f(&mut s);
            self.store.save_doc(DOC, &s).unwrap();
        }
    }

    #[test]
    fn notes_travel_change_and_go() {
        let cloud = tempfile::tempdir().unwrap();
        let (a, b) = (Computer::new(), Computer::new());
        let mut first = String::new();
        a.change(|s| {
            first = note(s, "one");
            s.outline_edits.insert("2.0".into(), None);
            s.bookmarks.push(Bookmark {
                id: "k".into(),
                name: "Here".into(),
                page: 2,
                created_at: model::now_string(),
            });
            s.marks.push(Mark {
                id: "m".into(),
                page: 0,
                colour: [1, 2, 3],
                kind: MarkKind::Ink {
                    points: vec![[0.1, 0.7]],
                    width: 1.3,
                },
                created_at: model::now_string(),
            });
        });
        let sent = a.sync(cloud.path());
        assert_eq!(b.sync(cloud.path()), sent);
        // Nothing new: nothing to do.
        assert!(
            run(&b.store, cloud.path(), &[], false)
                .unwrap()
                .updates
                .is_empty()
        );

        // Each adds one while the other is away; one is changed too.
        a.change(|s| {
            note(s, "from a");
        });
        b.change(|s| {
            note(s, "from b");
            s.find_mut(&first).unwrap().note = "Changed on b".into();
        });
        a.sync(cloud.path());
        let on_b = b.sync(cloud.path());
        assert_eq!(a.sync(cloud.path()), on_b);
        assert_eq!(on_b.excerpts.len(), 3);
        assert_eq!(on_b.find(&first).unwrap().note, "Changed on b");

        // Removed on one is removed on the other, and a third computer that
        // joins later doesn't bring it back.
        a.change(|s| {
            s.excerpts.retain(|x| x.id != first);
            s.outline_edits.clear();
            s.marks.clear();
        });
        a.sync(cloud.path());
        let c = Computer::new();
        let on_c = c.sync(cloud.path());
        assert_eq!(on_c.excerpts.len(), 2);
        assert_eq!(b.sync(cloud.path()), on_c);
        assert!(on_c.outline_edits.is_empty() && on_c.marks.is_empty());

        // Undoing the removal brings it back everywhere.
        let back = on_b.find(&first).unwrap().clone();
        a.change(|s| s.excerpts.insert(0, back));
        a.sync(cloud.path());
        assert!(b.sync(cloud.path()).find(&first).is_some());
    }

    #[test]
    fn notes_that_cannot_be_read_are_not_taken_as_removed() {
        let cloud = tempfile::tempdir().unwrap();
        let a = Computer::new();
        a.change(|s| {
            note(s, "one");
        });
        a.sync(cloud.path());
        fs::write(a.dir.path().join(format!("docs/{DOC}.json")), "{oops").unwrap();
        assert_eq!(a.sync(cloud.path()).excerpts.len(), 1);
    }

    #[test]
    fn items_from_a_newer_app_are_kept_but_not_shown() {
        let cloud = tempfile::tempdir().unwrap();
        let (a, b) = (Computer::new(), Computer::new());
        a.change(|s| {
            note(s, "one");
        });
        a.sync(cloud.path());
        let dir = cloud.path().join("MarkitPDF/notes").join(DOC);
        let mut newer = NotesFile::default();
        let new_kind = Item {
            at: 5,
            value: Some(serde_json::json!({"id": "z", "new": true})),
        };
        newer.items.insert("m:z".into(), new_kind.clone());
        write_json(&dir.join("other.json"), &newer).unwrap();
        b.sync(cloud.path());
        assert!(b.sync(cloud.path()).marks.is_empty());
        let kept: NotesFile = read_json(&record(&b.store, DOC)).unwrap();
        assert_eq!(kept.items["m:z"], new_kind);
    }

    #[test]
    fn pictures_go_along_but_names_cannot_lead_elsewhere() {
        let cloud = tempfile::tempdir().unwrap();
        let (a, b) = (Computer::new(), Computer::new());
        let png = a.store.save_image(DOC, &[9; 4], 1, 1).unwrap();
        a.change(|s| {
            let id = note(s, "one");
            s.find_mut(&id).unwrap().images.push(png.clone());
            let id = note(s, "two");
            let bad = "../../evil.png".to_string();
            s.find_mut(&id).unwrap().images.push(bad);
        });
        a.sync(cloud.path());
        let got = b.sync(cloud.path());
        assert_eq!(got.excerpts.len(), 1);
        assert!(b.store.image_dir(DOC).join(&png).is_file());
        assert!(!is_plain_name("..\\x.png", "png") && !is_plain_name(".png", "png"));
    }

    #[test]
    fn pdfs_are_copied_only_when_asked_and_nothing_private_goes() {
        let cloud = tempfile::tempdir().unwrap();
        let (a, b) = (Computer::new(), Computer::new());
        fs::write(a.dir.path().join("notion.json"), "secret").unwrap();
        fs::write(a.dir.path().join("settings.json"), "{}").unwrap();
        let bytes = b"%PDF-1.4 pretend";
        let path = a.dir.path().join("x.pdf");
        fs::write(&path, bytes).unwrap();
        let known = [RecentDoc {
            doc_id: crate::store::doc_id_for(bytes),
            title: "A/B: notes?".into(),
            path,
            opened_at: String::new(),
            last_page: 0,
            page_count: 3,
        }];
        a.store
            .save_doc(&known[0].doc_id, &DocState::new())
            .unwrap();
        run(&a.store, cloud.path(), &known, false).unwrap();
        assert!(!cloud.path().join("MarkitPDF/PDFs").exists());
        run(&a.store, cloud.path(), &known, true).unwrap();
        let got = run(&b.store, cloud.path(), &[], true).unwrap();
        assert_eq!(got.pdfs.len(), 1);
        assert_eq!(got.pdfs[0].title, "A/B: notes?");
        assert_eq!(fs::read(&got.pdfs[0].path).unwrap(), bytes);
        assert_eq!(got.devices.len(), 2);

        let mut all = vec![cloud.path().to_path_buf()];
        while let Some(p) = all.pop() {
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            assert!(!name.contains("notion") && !name.contains("settings"));
            if p.is_dir() {
                all.extend(names(&p).iter().map(|n| p.join(n)));
            }
        }
    }

    #[test]
    fn what_others_put_in_the_folder_is_checked() {
        let cloud = tempfile::tempdir().unwrap();
        let (a, b) = (Computer::new(), Computer::new());
        a.change(|s| {
            let id = note(s, "one");
            let link = |url: &str| model::Link {
                url: url.into(),
                name: "Paper".into(),
            };
            s.find_mut(&id).unwrap().links =
                vec![link("file://server/share/x.exe"), link("https://a.org/p")];
        });
        a.sync(cloud.path());
        let got = b.sync(cloud.path());
        let urls: Vec<&str> = got.excerpts[0].links.iter().map(|l| &*l.url).collect();
        assert_eq!(urls, ["https://a.org/p"]);
        // It settles: nothing is sent back and forth.
        assert!(
            run(&b.store, cloud.path(), &[], false)
                .unwrap()
                .updates
                .is_empty()
        );

        // Another PDF under this one's name isn't offered.
        let base = cloud.path().join("MarkitPDF");
        fs::create_dir_all(base.join("PDFs")).unwrap();
        fs::write(base.join("PDFs/x.pdf"), b"%PDF-1.4 other").unwrap();
        let file = NotesFile {
            title: "x".into(),
            pdf: Some("x.pdf".into()),
            ..Default::default()
        };
        write_json(&base.join("notes").join(DOC).join("other.json"), &file).unwrap();
        assert!(
            run(&b.store, cloud.path(), &[], false)
                .unwrap()
                .pdfs
                .is_empty()
        );
    }

    #[test]
    fn a_missing_folder_says_so() {
        let a = Computer::new();
        let e = run(&a.store, Path::new("/nowhere/at/all"), &[], false);
        assert!(e.is_err());
    }

    #[test]
    fn finds_cloud_folders() {
        let home = tempfile::tempdir().unwrap();
        for d in [
            "Library/CloudStorage/GoogleDrive-me/My Drive",
            "Library/Mobile Documents/com~apple~CloudDocs",
            "Dropbox",
        ] {
            fs::create_dir_all(home.path().join(d)).unwrap();
        }
        let found: Vec<String> = clouds_in(home.path()).into_iter().map(|c| c.0).collect();
        assert!(found.ends_with(&[
            "Google Drive".into(),
            "iCloud Drive".into(),
            "Dropbox".into()
        ]));
    }
}

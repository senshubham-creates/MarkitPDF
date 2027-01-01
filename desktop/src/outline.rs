//! The bookmark tree: the PDF's own bookmarks with your changes to them,
//! and your own ones among them in page order.

use std::collections::BTreeMap;

use crate::model::{Bookmark, DocState};
use crate::pdf::OutlineItem;

/// Which bookmark a row is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    /// The PDF's own, by its place ("2.0": the first one under the third).
    Pdf(String),
    /// One you added, by its id.
    Own(String),
}

#[derive(Clone, Debug, PartialEq)]
struct Node {
    key: Key,
    name: String,
    page: Option<usize>,
    y: Option<f32>,
    children: Vec<Node>,
}

/// A line of the tree, ready to draw.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub key: Key,
    pub name: String,
    pub page: Option<usize>,
    pub y: Option<f32>,
    pub has_children: bool,
    pub closed: bool,
    /// For each level down to this row: does its line go on below?
    /// (One entry for the top level, and so on; the last is its own.)
    pub lines: Vec<bool>,
}

/// Bookmarks in this PDF, yours included.
pub struct Tree(Vec<Node>);

fn nodes(items: &[OutlineItem], at: &str, edits: &BTreeMap<String, Option<String>>) -> Vec<Node> {
    let mut out = Vec::new();
    for (i, item) in items.iter().enumerate() {
        let place = if at.is_empty() {
            i.to_string()
        } else {
            format!("{at}.{i}")
        };
        let children = nodes(&item.children, &place, edits);
        let name = match edits.get(&place) {
            // Removed: the ones under it move up into its place.
            Some(None) => {
                out.extend(children);
                continue;
            }
            Some(Some(name)) => name.clone(),
            None => item.title.clone(),
        };
        out.push(Node {
            key: Key::Pdf(place),
            name,
            page: item.page,
            y: item.y,
            children,
        });
    }
    out
}

impl Tree {
    pub fn new(outline: &[OutlineItem], state: &DocState) -> Tree {
        let mut top = nodes(outline, "", &state.outline_edits);
        let mut own: Vec<&Bookmark> = state.bookmarks.iter().collect();
        own.sort_by_key(|b| b.page);
        if !own.is_empty() {
            // Many PDFs keep everything under one bookmark with the title.
            let list = match top.as_mut_slice() {
                [only] if !only.children.is_empty() => &mut only.children,
                _ => &mut top,
            };
            for b in own {
                let at = list
                    .iter()
                    .position(|n| n.page.is_some_and(|p| p > b.page))
                    .unwrap_or(list.len());
                list.insert(
                    at,
                    Node {
                        key: Key::Own(b.id.clone()),
                        name: b.name.clone(),
                        page: Some(b.page),
                        y: None,
                        children: Vec::new(),
                    },
                );
            }
        }
        Tree(top)
    }

    pub fn len(&self) -> usize {
        fn count(n: &[Node]) -> usize {
            n.iter().map(|n| 1 + count(&n.children)).sum()
        }
        count(&self.0)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Places of the bookmarks that have others under them.
    pub fn parents(&self) -> Vec<String> {
        fn walk(list: &[Node], out: &mut Vec<String>) {
            for n in list.iter().filter(|n| !n.children.is_empty()) {
                if let Key::Pdf(p) = &n.key {
                    out.push(p.clone());
                }
                walk(&n.children, out);
            }
        }
        let mut out = Vec::new();
        walk(&self.0, &mut out);
        out
    }

    /// Which ones to show closed at first: none in a short list, else all
    /// but a single one at the top.
    pub fn closed_at_first(&self) -> Vec<String> {
        if self.len() <= 40 {
            return Vec::new();
        }
        let mut all = self.parents();
        if self.0.len() == 1 && !all.is_empty() {
            all.remove(0);
        }
        all
    }

    /// The rows to draw. With a `query`, only the matching ones, as a plain
    /// list.
    pub fn rows(&self, closed: &dyn Fn(&str) -> bool, query: &str) -> Vec<Row> {
        let q = query.trim().to_lowercase();
        let mut out = Vec::new();
        walk(&self.0, closed, &q, &mut Vec::new(), &mut out);
        if !q.is_empty() {
            let n = out.len();
            for (i, r) in out.iter_mut().enumerate() {
                r.lines = vec![i + 1 < n];
            }
        }
        out
    }
}

fn walk(
    list: &[Node],
    closed: &dyn Fn(&str) -> bool,
    q: &str,
    lines: &mut Vec<bool>,
    out: &mut Vec<Row>,
) {
    for (i, n) in list.iter().enumerate() {
        lines.push(i + 1 < list.len());
        let shut = match &n.key {
            Key::Pdf(p) => closed(p),
            Key::Own(_) => false,
        };
        let searching = !q.is_empty();
        if !searching || n.name.to_lowercase().contains(q) {
            out.push(Row {
                key: n.key.clone(),
                name: n.name.clone(),
                page: n.page,
                y: n.y,
                has_children: !searching && !n.children.is_empty(),
                closed: shut,
                lines: lines.clone(),
            });
        }
        if searching || !shut {
            walk(&n.children, closed, q, lines, out);
        }
        lines.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(title: &str, page: usize, children: Vec<OutlineItem>) -> OutlineItem {
        OutlineItem {
            title: title.into(),
            page: Some(page),
            y: None,
            children,
        }
    }

    fn sample() -> Vec<OutlineItem> {
        vec![
            item("One", 0, vec![]),
            item(
                "Two",
                1,
                vec![item("Two a", 1, vec![]), item("Two b", 2, vec![])],
            ),
            item("Three", 4, vec![]),
        ]
    }

    fn own(state: &mut DocState, id: &str, page: usize) {
        state.bookmarks.push(Bookmark {
            id: id.into(),
            name: id.into(),
            page,
            created_at: "t".into(),
        });
    }

    fn names(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|r| r.name.as_str()).collect()
    }

    #[test]
    fn your_bookmarks_sit_among_the_pdfs_own_by_page() {
        let mut s = DocState::new();
        own(&mut s, "late", 9);
        own(&mut s, "mine", 2);
        let t = Tree::new(&sample(), &s);
        assert_eq!(t.len(), 7);
        let rows = t.rows(&|_| false, "");
        assert_eq!(
            names(&rows),
            ["One", "Two", "Two a", "Two b", "mine", "Three", "late"]
        );
        assert_eq!(rows[3].lines, [true, false]);
        assert_eq!(rows[6].lines, [false]);
        let shut = t.rows(&|p| p == "1", "");
        assert_eq!(names(&shut), ["One", "Two", "mine", "Three", "late"]);
        assert!(shut[1].has_children && shut[1].closed);
    }

    #[test]
    fn renaming_and_removing_the_pdfs_own() {
        let mut s = DocState::new();
        s.outline_edits.insert("1".into(), None);
        s.outline_edits.insert("1.1".into(), Some("New".into()));
        let rows = Tree::new(&sample(), &s).rows(&|_| false, "");
        // The ones under a removed bookmark stay.
        assert_eq!(names(&rows), ["One", "Two a", "New", "Three"]);
        assert_eq!(rows[2].key, Key::Pdf("1.1".into()));
    }

    #[test]
    fn searching_looks_inside_closed_ones() {
        let t = Tree::new(&sample(), &DocState::new());
        let rows = t.rows(&|_| true, " TWO ");
        assert_eq!(names(&rows), ["Two", "Two a", "Two b"]);
        assert_eq!(rows[2].lines, [false]);
        assert!(!rows[0].has_children);
    }

    #[test]
    fn one_title_bookmark_keeps_yours_inside_it() {
        let mut s = DocState::new();
        own(&mut s, "mine", 1);
        let rows = Tree::new(&[item("Book", 0, sample())], &s).rows(&|_| false, "");
        assert_eq!(
            names(&rows),
            ["Book", "One", "Two", "Two a", "Two b", "mine", "Three"]
        );
        // With no bookmarks in the PDF, yours stand alone.
        let t = Tree::new(&[], &s);
        assert_eq!(names(&t.rows(&|_| false, "")), ["mine"]);
        // A long list starts closed, but for the single one at the top.
        let many = (0..50).map(|i| item("x", i, sample())).collect();
        let t = Tree::new(&[item("Book", 0, many)], &DocState::new());
        assert!(!t.closed_at_first().contains(&"0".to_string()));
        assert_eq!(
            names(&t.rows(&|p| t.closed_at_first().contains(&p.into()), "")).len(),
            51
        );
    }
}

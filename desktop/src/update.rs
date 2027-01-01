//! Says when there is a newer version, so that security fixes reach people.
//!
//! Once a day the app reads the public list of releases on GitHub. Nothing
//! about you or your PDFs is sent. Downloading is left to you: the button
//! opens the release's page in the browser.

use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use anyhow::{Result, ensure};
use serde_json::Value;

const RELEASES: &str =
    "https://api.github.com/repos/senshubham-creates/MarkitPDF/releases?per_page=20";
const PAGE: &str = "https://github.com/senshubham-creates/MarkitPDF/releases/tag/";

/// "v1.2.3" as numbers. `None` for anything else, test versions such as
/// "v1.2.3-test1" among them.
fn number(tag: &str) -> Option<[u32; 3]> {
    let mut parts = tag.strip_prefix('v').unwrap_or(tag).split('.');
    let mut next = || {
        let p = parts.next()?;
        p.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| p.parse().ok())?
    };
    let out = [next()?, next()?, next()?];
    parts.next().is_none().then_some(out)
}

/// The newest release in GitHub's list, if it is newer than `mine`.
fn newest(list: &Value, mine: &str) -> Option<String> {
    let mine = number(mine)?;
    list.as_array()?
        .iter()
        .filter(|r| r["draft"] != true && r["prerelease"] != true)
        .filter_map(|r| {
            let tag = r["tag_name"].as_str()?;
            Some((number(tag)?, tag))
        })
        .filter(|(n, _)| *n > mine)
        .max()
        .map(|(_, tag)| tag.to_string())
}

/// The release's page.
pub fn page(tag: &str) -> String {
    format!("{PAGE}{tag}")
}

/// Today, as it is kept in the settings ("2027-01-01").
pub fn today() -> String {
    time::OffsetDateTime::now_utc().date().to_string()
}

/// Looks for a newer version in the background: its tag, or `None`.
pub fn look(ctx: eframe::egui::Context) -> Receiver<Result<Option<String>>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let _ = tx.send(ask());
        ctx.request_repaint();
    });
    rx
}

fn ask() -> Result<Option<String>> {
    let mut answer = crate::notion::https_agent(Duration::from_secs(20))
        .get(RELEASES)
        .header("User-Agent", "MarkitPDF")
        .header("Accept", "application/vnd.github+json")
        .call()?;
    ensure!(answer.status().is_success(), "GitHub: {}", answer.status());
    let list: Value = answer.body_mut().read_json()?;
    Ok(newest(&list, env!("CARGO_PKG_VERSION")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn finds_the_newest_proper_release() {
        let list = json!([
            {"tag_name": "v0.10.0"},
            {"tag_name": "v0.9.1"},
            {"tag_name": "v3.0.0-test1"},
            {"tag_name": "v4.0.0", "draft": true},
            {"tag_name": "v5.0.0", "prerelease": true},
            {"tag_name": "v6.0.0/../../x"},
        ]);
        assert_eq!(newest(&list, "0.9.0").as_deref(), Some("v0.10.0"));
        assert_eq!(newest(&list, "0.10.0"), None);
        assert_eq!(newest(&json!({"message": "slow down"}), "0.1.0"), None);
        assert!(number(env!("CARGO_PKG_VERSION")).is_some());
        assert!(crate::web::is_web(&page("v0.10.0")));
    }
}

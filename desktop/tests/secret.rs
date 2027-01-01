//! The Notion token goes into the system's password store, not into a file.
#![cfg(any(target_os = "macos", windows))]

use markitpdf::{notion::Config, secret};

#[test]
fn the_token_is_kept_by_the_system() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("notion.json");
    // As an earlier version left it: it moves out of the file.
    std::fs::write(&file, r#"{"token":"ntn_old"}"#).unwrap();
    let c = Config::load(dir.path());
    assert!(c.stored && c.connected());
    assert!(!std::fs::read_to_string(&file).unwrap().contains("ntn_"));

    let mut c = Config::load(dir.path());
    assert!(c.token.is_empty() && c.connected());
    c.unlock().unwrap();
    assert_eq!(c.token, "ntn_old");
    c.set_token("ntn_new");
    c.save(dir.path()).unwrap();
    assert!(!std::fs::read_to_string(&file).unwrap().contains("ntn_"));
    assert_eq!(secret::get().unwrap(), "ntn_new");

    c.disconnect().unwrap();
    assert!(!c.connected() && secret::get().is_err());
}

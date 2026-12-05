// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Syed Mutaib

//! "What's new": after an update, show the lab what was added, changed, fixed or removed, in plain words.
//! The text comes from CHANGELOG.md, which is built into the program.
use labdesk_core::update::is_newer;

pub const CHANGELOG: &str = include_str!("../../../CHANGELOG.md");

/// The sections of `changelog` for versions after `last` up to and including `current`, as plain text. None if there are none.
pub fn notes_since(changelog: &str, last: &str, current: &str) -> Option<String> {
    let mut out = String::new();
    let mut take = false;
    for line in changelog.lines() {
        if let Some(h) = line.strip_prefix("## [") {
            let ver = h.split(']').next().unwrap_or("");
            take = ver != "Unreleased" && is_newer(ver, last) && !is_newer(ver, current);
            if take { if !out.is_empty() { out.push('\n'); } out.push_str(&format!("VERSION {ver}\n")); }
            continue;
        }
        if !take { continue; }
        let t = line.trim();
        if t.is_empty() { if !out.ends_with("\n\n") { out.push('\n'); } continue; }
        if let Some(sec) = t.strip_prefix("### ") { out.push_str(&format!("\n{}\n", sec.to_uppercase())); continue; }
        let t = t.replace("**", "").replace('`', "");
        match t.strip_prefix("- ") { Some(item) => out.push_str(&format!("•  {item}\n")), None => { out.push_str(&t); out.push('\n'); } }
    }
    let out = out.trim().to_string();
    if out.is_empty() { None } else { Some(out) }
}

#[cfg(test)]
mod tests {
    use super::*;
    const LOG: &str = "# Changelog\n\n## [Unreleased]\n- not yet\n\n## [1.1.0] - Big one\n### Added\n- **Quick view** for tests\n### Removed\n- Old `thing`\n\n## [1.0.1]\n### Fixed\n- A bug\n\n## [1.0.0]\nFirst.\n";
    #[test]
    fn only_versions_after_the_last_seen_are_shown() {
        let t = notes_since(LOG, "1.0.0", "1.1.0").unwrap();
        assert!(t.contains("VERSION 1.1.0") && t.contains("VERSION 1.0.1") && !t.contains("VERSION 1.0.0") && !t.contains("not yet"));
        assert!(t.contains("•  Quick view for tests") && t.contains("ADDED") && t.contains("REMOVED") && t.contains("•  Old thing"));
        assert!(notes_since(LOG, "1.1.0", "1.1.0").is_none());
        let up_to_101 = notes_since(LOG, "1.0.0", "1.0.1").unwrap();
        assert!(!up_to_101.contains("1.1.0"), "versions newer than this program are not shown");
    }
    #[test]
    fn the_real_changelog_has_notes_for_this_version() {
        assert!(notes_since(CHANGELOG, "0.0.1", env!("CARGO_PKG_VERSION")).is_some());
    }
}

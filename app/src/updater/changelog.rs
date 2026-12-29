//! What's new notes: reads them from the release notes, for this version and for updates.

use super::CURRENT_VERSION;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    New = 1,
    Improved = 2,
    Fixed = 3,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangelogEntry {
    pub kind: ChangeKind,
    pub label: String,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangelogNotes {
    pub version: String,
    pub entries: Vec<ChangelogEntry>,
}

fn entry(kind: ChangeKind, label: &str, detail: &str) -> ChangelogEntry {
    ChangelogEntry {
        kind,
        label: label.to_string(),
        detail: detail.to_string(),
    }
}

fn infer_kind(text: &str) -> ChangeKind {
    let lower = text.trim().to_ascii_lowercase();
    if lower.starts_with("fix") || lower.contains("fixed ") || lower.contains("bug") {
        ChangeKind::Fixed
    } else if lower.starts_with("add") || lower.starts_with("new") {
        ChangeKind::New
    } else {
        ChangeKind::Improved
    }
}

/// Groups changelog entries under New / Improved / Fixed section headers `(kind, label, detail)`.
pub fn grouped_rows(entries: &[ChangelogEntry]) -> Vec<(i32, String, String)> {
    let mut out = Vec::new();
    for (kind, title) in [
        (ChangeKind::New, "New"),
        (ChangeKind::Improved, "Improved"),
        (ChangeKind::Fixed, "Fixed"),
    ] {
        let mut iter = entries.iter().filter(|e| e.kind == kind).peekable();
        if iter.peek().is_some() {
            out.push((0, title.to_string(), String::new()));
            for e in iter {
                out.push((kind as i32, e.label.clone(), e.detail.clone()));
            }
        }
    }
    out
}

/// The notes for this version come from the same file the release page uses.
pub fn current_version_changelog() -> ChangelogNotes {
    parse_release_changelog(&format!("v{CURRENT_VERSION}"), include_str!("../../../docs/release-notes.md"))
}

fn clean_bullet(line: &str, section_kind: Option<ChangeKind>) -> Option<ChangelogEntry> {
    let trimmed = line.trim();
    let body = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
        .or_else(|| trimmed.strip_prefix("• "))?;
    let clean = body.replace("**", "").replace('`', "").trim().to_string();
    if clean.is_empty()
        || clean.starts_with("SHA-256")
        || clean.starts_with("Built automatically from commit")
    {
        return None;
    }
    let kind = section_kind.unwrap_or_else(|| infer_kind(&clean));
    if let Some((left, right)) = clean.split_once(": ") {
        let l = left.trim();
        let r = right.trim();
        if !l.is_empty() && l.len() <= 32 && !r.is_empty() {
            return Some(entry(kind, l, r));
        }
    }
    Some(entry(kind, "", &clean))
}

/// Reads the bullets under `### New`, `### Improved`, `### Fixed` or `### Simple` headings.
/// Releases up to v3.0.1 also have an `### Advanced` list, which is skipped.
pub fn parse_release_changelog(tag: &str, body: &str) -> ChangelogNotes {
    let mut entries = Vec::new();
    // Bullets under other headings, used when a release has none of the headings above.
    let mut other = Vec::new();
    let mut in_changes = false;
    let mut skip = false;
    let mut section_kind: Option<ChangeKind> = None;

    for line in body.lines() {
        let lower = line.trim().to_ascii_lowercase();
        if lower.starts_with('#') {
            skip = lower.contains("advanced");
            section_kind = if lower.contains("new") || lower.contains("added") {
                Some(ChangeKind::New)
            } else if lower.contains("improved") || lower.contains("changed") {
                Some(ChangeKind::Improved)
            } else if lower.contains("fixed") || lower.contains("bug") {
                Some(ChangeKind::Fixed)
            } else {
                None
            };
            in_changes = section_kind.is_some() || lower.contains("simple") || lower.contains("highlights");
            continue;
        }
        if skip {
            continue;
        }
        if let Some(item) = clean_bullet(line, section_kind) {
            if in_changes {
                entries.push(item);
            } else {
                other.push(item);
            }
        }
    }

    if entries.is_empty() {
        entries = other;
    }
    if entries.is_empty() {
        entries.push(entry(
            ChangeKind::New,
            "Update ready",
            &format!("Release {tag} is available on SourceForge"),
        ));
    }
    ChangelogNotes { version: tag.to_string(), entries }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_changelog_matches_crate_version() {
        let notes = current_version_changelog();
        assert_eq!(notes.version, format!("v{CURRENT_VERSION}"));
        for kind in [ChangeKind::New, ChangeKind::Improved, ChangeKind::Fixed] {
            assert!(notes.entries.iter().any(|e| e.kind == kind), "no {kind:?} notes");
        }
        assert!(notes.entries.iter().all(|e| !e.label.is_empty()), "a label is missing or too long");
        let rows = grouped_rows(&notes.entries);
        assert_eq!(rows.first().map(|r| r.0), Some(0));
    }

    #[test]
    fn release_notes_skip_the_old_advanced_list() {
        let body = "\
### Simple
- **Speed boost:** Faster and lighter
- Cleaner settings layout

### Advanced
- **91% less RAM:** Idle RAM cut from 25.1 MB to 2.3 MB
- **Settings tabs:** Split into 4 zero-scroll tabs

**SHA-256 (`Relay.exe`):** `0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef`";
        let notes = parse_release_changelog("v2.4.0", body);
        assert_eq!(notes.version, "v2.4.0");
        assert_eq!(
            notes.entries,
            vec![
                entry(ChangeKind::Improved, "Speed boost", "Faster and lighter"),
                entry(ChangeKind::Improved, "", "Cleaner settings layout")
            ]
        );
        let rows = grouped_rows(&notes.entries);
        assert_eq!(rows[0], (0, "Improved".to_string(), String::new()));
        assert_eq!(rows.len(), 3);
    }

    #[test]
    fn release_notes_use_their_headings() {
        let notes = parse_release_changelog(
            "v3.0.2",
            "### New\n- **Sound:** On every click\n\n### Fixed\n- **Menu:** Stays closed\n\n### Downloads\n- **`Relay.exe`** - x64",
        );
        assert_eq!(
            notes.entries,
            vec![
                entry(ChangeKind::New, "Sound", "On every click"),
                entry(ChangeKind::Fixed, "Menu", "Stays closed")
            ]
        );
    }
}

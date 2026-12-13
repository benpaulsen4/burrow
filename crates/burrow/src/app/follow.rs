//! What following a link does (ED-10, LINK-01, LINK-02): the pure half. The
//! editor reports a click or Alt+Enter on a link as a `LinkRef`; the window
//! asks `plan` what it points at, against the index, and then acts on the
//! answer. No GTK in here.

use crate::editor::images::percent_decode;
use burrow_core::index::Index;
use burrow_core::markdown::{LinkKind, LinkRef};
use burrow_core::title;
use burrow_core::vault::is_note_path;
use std::path::{Path, PathBuf};

/// Where a link leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    /// A note in the vault, and the heading to scroll to (LINK-01). A link
    /// that only names a heading (`[[#Heading]]`) leads to its own note.
    Note {
        path: PathBuf,
        heading: Option<String>,
    },
    /// An unresolved wikilink: make a note with this title, fixed from the
    /// start (NOTE-03, ED-10). `folder` is the vault-relative folder the
    /// link's path names (made if it is missing, as Obsidian does); `None`
    /// for a bare name, which goes where new notes go (NOTE-02).
    Create {
        folder: Option<PathBuf>,
        title: String,
    },
    /// A target that would land outside the vault: refused.
    Outside(String),
    /// A file that isn't a note: the default app opens it (vault-relative).
    File(PathBuf),
    /// A web (or `mailto:`) link, for `gtk::UriLauncher`.
    Web(String),
    /// A Markdown link to a file that isn't there.
    Missing(String),
}

/// What `link`, found in the note `from`, leads to.
pub fn plan(ix: &Index, from: &Path, link: &LinkRef) -> Plan {
    let cat = ix.catalog();
    match link.kind {
        LinkKind::Auto => Plan::Web(web_url(&link.target)),
        LinkKind::Wiki => {
            let target = link.target.trim();
            if target.is_empty() {
                return Plan::Note {
                    path: from.to_path_buf(),
                    heading: link.heading.clone(),
                };
            }
            match cat.resolve_wiki(from, target) {
                Some(r) if is_note_path(&r.path) => Plan::Note {
                    path: r.path,
                    heading: link.heading.clone(),
                },
                Some(r) => Plan::File(r.path),
                None => create_plan(from, target),
            }
        }
        LinkKind::Markdown => {
            use burrow_core::links::MdTarget;
            let fragment = fragment_of(&link.target);
            match cat.resolve_markdown(from, &link.target) {
                MdTarget::Note(path) => Plan::Note {
                    path,
                    heading: fragment,
                },
                MdTarget::File(path) => Plan::File(path),
                MdTarget::Web(url) => Plan::Web(web_url(&url)),
                MdTarget::Missing(_) => Plan::Missing(link.target.clone()),
            }
        }
    }
}

/// A `//host/x` link has no scheme, which `UriLauncher` needs.
fn web_url(url: &str) -> String {
    let url = url.trim();
    if url.starts_with("//") {
        format!("https:{url}")
    } else {
        url.to_string()
    }
}

/// The `#fragment` of a Markdown link's URL, decoded: the heading to scroll
/// to. `None` if there is none or it is empty.
fn fragment_of(url: &str) -> Option<String> {
    let (_, frag) = url.trim().split_once('#')?;
    let frag = percent_decode(frag);
    (!frag.trim().is_empty()).then_some(frag)
}

/// Where the note for an unresolved wikilink goes (ED-10):
/// - a bare name: the new-note location;
/// - `Projects/Plan` or `/Projects/Plan`: that vault path, folders made;
/// - `./Plan`, `../x/Plan`: against the linking note's folder, and refused if
///   that climbs out of the vault;
/// - a file extension other than `.md` (`diagram.png`): nothing to create, so
///   it is reported as not found.
fn create_plan(from: &Path, target: &str) -> Plan {
    let target = target.trim();
    if has_other_extension(target) {
        return Plan::Missing(target.to_string());
    }
    let title = title_of_target(target);
    let relative = target.starts_with("./") || target.starts_with("../");
    if !relative && !target.contains('/') {
        return Plan::Create {
            folder: None,
            title,
        };
    }
    let mut parts: Vec<&str> = Vec::new();
    if relative {
        parts.extend(
            from.parent()
                .into_iter()
                .flat_map(Path::components)
                .filter_map(|c| c.as_os_str().to_str()),
        );
    }
    let dirs = target.rsplit_once('/').map_or("", |(d, _)| d);
    for part in dirs.split('/') {
        match part.trim() {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return Plan::Outside(target.to_string());
                }
            }
            p => parts.push(p),
        }
    }
    Plan::Create {
        folder: Some(parts.iter().collect()),
        title,
    }
}

/// A file extension that isn't `.md`: one to five letters or digits with a
/// letter among them (so `v1.2 notes` and `Dr. Who` are still note names).
fn has_other_extension(target: &str) -> bool {
    let name = target.rsplit('/').next().unwrap_or(target);
    let Some((_, ext)) = name.rsplit_once('.') else {
        return false;
    };
    !ext.eq_ignore_ascii_case("md")
        && (1..=5).contains(&ext.len())
        && ext.bytes().all(|b| b.is_ascii_alphanumeric())
        && ext.bytes().any(|b| b.is_ascii_alphabetic())
}

/// The title of the note an unresolved wikilink makes: the last part of the
/// target without a `.md`.
pub fn title_of_target(target: &str) -> String {
    let name = target.trim().rsplit('/').next().unwrap_or("").trim();
    strip_md(name).trim().to_string()
}

/// `name` without a trailing `.md`, in any case.
pub fn strip_md(name: &str) -> &str {
    match name.len().checked_sub(3) {
        Some(at) if name.is_char_boundary(at) && name[at..].eq_ignore_ascii_case(".md") => {
            &name[..at]
        }
        _ => name,
    }
}

/// Whether `folder`'s parts can all be folder names (no hidden or invalid
/// ones, so `.burrow` and `.obsidian` can't be made by a link).
pub fn can_name_folders(folder: &Path) -> bool {
    folder
        .components()
        .all(|c| c.as_os_str().to_str().is_some_and(can_name_a_note))
}

/// Whether `title` can name a note (NOTE-04's rules).
pub fn can_name_a_note(title: &str) -> bool {
    title::validate_title(title).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use burrow_core::markdown::{Pos, Range};

    fn ix() -> Index {
        let mut ix = Index::default();
        for (p, t) in [
            ("A.md", "# One\n## Two\n"),
            ("sub/B.md", "text\n"),
            ("Aliased.md", "---\naliases: [Nick]\n---\n"),
        ] {
            ix.update(Path::new(p), t);
        }
        for f in ["img/pic.png", "docs/spec.pdf"] {
            ix.add_file(PathBuf::from(f));
        }
        ix
    }

    fn link(kind: LinkKind, target: &str, heading: Option<&str>) -> LinkRef {
        LinkRef {
            kind,
            range: Range::new(Pos::new(0, 0), Pos::new(0, 1)),
            target: target.into(),
            heading: heading.map(Into::into),
            alias: None,
        }
    }

    fn plan_of(from: &str, l: LinkRef) -> Plan {
        plan(&ix(), Path::new(from), &l)
    }

    #[test]
    fn a_dotted_target_that_looks_like_an_extension_creates_nothing() {
        let at = |t: &str| plan_of("x.md", link(LinkKind::Wiki, t, None));
        assert_eq!(at("2026.Q1"), Plan::Missing("2026.Q1".into()));
        assert_eq!(at("Mr.Smith"), Plan::Missing("Mr.Smith".into()));
    }

    fn note(p: &str, h: Option<&str>) -> Plan {
        Plan::Note {
            path: p.into(),
            heading: h.map(Into::into),
        }
    }

    #[test]
    fn a_wikilink_opens_its_note_and_heading() {
        assert_eq!(
            plan_of("x.md", link(LinkKind::Wiki, "B", None)),
            note("sub/B.md", None)
        );
        assert_eq!(
            plan_of("x.md", link(LinkKind::Wiki, "a", Some("Two"))),
            note("A.md", Some("Two"))
        );
    }

    #[test]
    fn an_alias_opens_its_note() {
        assert_eq!(
            plan_of("x.md", link(LinkKind::Wiki, "Nick", None)),
            note("Aliased.md", None)
        );
    }

    #[test]
    fn a_heading_only_link_stays_in_its_note() {
        assert_eq!(
            plan_of("sub/B.md", link(LinkKind::Wiki, "", Some("Top"))),
            note("sub/B.md", Some("Top"))
        );
    }

    #[test]
    fn an_unresolved_wikilink_makes_a_note_titled_by_its_target() {
        let create = |t: &str| Plan::Create {
            folder: None,
            title: t.into(),
        };
        assert_eq!(
            plan_of("x.md", link(LinkKind::Wiki, "Router manual", None)),
            create("Router manual")
        );
        assert_eq!(
            plan_of("x.md", link(LinkKind::Wiki, "Plan.MD", None)),
            create("Plan")
        );
    }

    #[test]
    fn an_unresolved_path_makes_the_note_there() {
        let at = |from: &str, t: &str| plan_of(from, link(LinkKind::Wiki, t, None));
        let create = |f: &str, t: &str| Plan::Create {
            folder: Some(f.into()),
            title: t.into(),
        };
        assert_eq!(at("x.md", "Projects/Plan"), create("Projects", "Plan"));
        assert_eq!(
            at("a/b/x.md", "/Projects/Plan.md"),
            create("Projects", "Plan")
        );
        assert_eq!(at("x.md", "A/B/Deep/Plan"), create("A/B/Deep", "Plan"));
        assert_eq!(at("a/b/x.md", "./Plan"), create("a/b", "Plan"));
        assert_eq!(at("a/b/x.md", "../Plan"), create("a", "Plan"));
        assert_eq!(at("a/b/x.md", "../../Plan"), create("", "Plan"));
        assert_eq!(at("x.md", "./Plan"), create("", "Plan"));
        assert_eq!(
            at("a/x.md", "../../Plan"),
            Plan::Outside("../../Plan".into())
        );
        assert_eq!(at("x.md", "../Plan"), Plan::Outside("../Plan".into()));
        assert_eq!(
            at("a/x.md", "q/../../../Plan"),
            Plan::Outside("q/../../../Plan".into())
        );
    }

    #[test]
    fn an_unresolved_file_name_with_an_extension_creates_nothing() {
        let at = |t: &str| plan_of("x.md", link(LinkKind::Wiki, t, None));
        assert_eq!(at("diagram.png"), Plan::Missing("diagram.png".into()));
        assert_eq!(at("docs/other.PDF"), Plan::Missing("docs/other.PDF".into()));
        // Dots in a note's name aren't an extension.
        for name in ["v1.2 notes", "Dr. Who", "ver 2.0", "a.b c"] {
            assert!(matches!(at(name), Plan::Create { .. }), "{name}");
        }
    }

    #[test]
    fn folders_made_by_a_link_must_be_ordinary_names() {
        assert!(can_name_folders(Path::new("A/B")));
        assert!(can_name_folders(Path::new("")));
        assert!(!can_name_folders(Path::new(".burrow")));
        assert!(!can_name_folders(Path::new("A/.obsidian")));
        assert!(!can_name_folders(Path::new("a:b")));
    }

    #[test]
    fn a_wikilink_to_another_kind_of_file_opens_it_with_the_default_app() {
        assert_eq!(
            plan_of("x.md", link(LinkKind::Wiki, "spec.pdf", None)),
            Plan::File("docs/spec.pdf".into())
        );
    }

    #[test]
    fn markdown_links_resolve_like_obsidian() {
        let md = |u: &str| plan_of("sub/C.md", link(LinkKind::Markdown, u, None));
        assert_eq!(md("B.md"), note("sub/B.md", None));
        // Not next to the note: the vault path, then the name (LINK-02).
        assert_eq!(md("A.md#Two"), note("A.md", Some("Two")));
        assert_eq!(md("../A.md#Two%20x"), note("A.md", Some("Two x")));
        assert_eq!(md("../docs/spec.pdf"), Plan::File("docs/spec.pdf".into()));
        assert_eq!(md("missing.md"), Plan::Missing("missing.md".into()));
        assert_eq!(md("#Top"), note("sub/C.md", Some("Top")));
    }

    #[test]
    fn web_links_go_to_the_uri_launcher() {
        let web = |kind, u: &str| plan_of("x.md", link(kind, u, None));
        assert_eq!(
            web(LinkKind::Markdown, "https://e.com/a b"),
            Plan::Web("https://e.com/a b".into())
        );
        assert_eq!(
            web(LinkKind::Markdown, "mailto:a@b.c"),
            Plan::Web("mailto:a@b.c".into())
        );
        assert_eq!(
            web(LinkKind::Markdown, "//e.com/x"),
            Plan::Web("https://e.com/x".into())
        );
        assert_eq!(
            web(LinkKind::Auto, "http://e.com"),
            Plan::Web("http://e.com".into())
        );
    }

    #[test]
    fn titles_from_targets() {
        assert_eq!(title_of_target(" Note "), "Note");
        assert_eq!(title_of_target("a/b/Note.md"), "Note");
        assert_eq!(title_of_target("Café.md"), "Café");
        assert_eq!(title_of_target("é"), "é");
        assert_eq!(title_of_target(".md"), "");
        assert!(can_name_a_note("Router manual"));
        assert!(!can_name_a_note(""));
        assert!(!can_name_a_note("a:b"));
    }
}

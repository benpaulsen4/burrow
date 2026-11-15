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
    /// start (NOTE-03, ED-10).
    Create { title: String },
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
                None => Plan::Create {
                    title: title_of_target(target),
                },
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

/// The title of the note an unresolved wikilink makes: the last part of the
/// target without a `.md` (the note goes where new notes go, NOTE-02, so a
/// folder part is dropped).
pub fn title_of_target(target: &str) -> String {
    let name = target.trim().rsplit('/').next().unwrap_or("").trim();
    let stem = match name.len().checked_sub(3) {
        Some(at) if name.is_char_boundary(at) && name[at..].eq_ignore_ascii_case(".md") => {
            &name[..at]
        }
        _ => name,
    };
    stem.trim().to_string()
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
        let create = |t: &str| Plan::Create { title: t.into() };
        assert_eq!(
            plan_of("x.md", link(LinkKind::Wiki, "Router manual", None)),
            create("Router manual")
        );
        // A folder part and a `.md` don't make it into the title.
        assert_eq!(
            plan_of("x.md", link(LinkKind::Wiki, "nowhere/Plan.MD", None)),
            create("Plan")
        );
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

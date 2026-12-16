//! Image embeds (spec ED-11): where the file is, how big to show it, and
//! decoding it off the main thread.

use burrow_core::links::percent_decode;
use burrow_core::markdown::ImageSource;
pub use burrow_core::markdown::{PLACEHOLDER, display_size};
use std::path::{Path, PathBuf};

/// The file an image source refers to, relative to the note's folder.
/// A `Path` is only ever a filesystem path, never a URI (ED-11 privacy):
/// `ftp:x`, `file:///x`, `data:…` and `//host/x` are file names here, and
/// nothing reaches the network.
/// This is the fallback: in the app the note's `Catalog` finds images
/// (`Catalog::resolve_image`: the note's folder, then the vault root for
/// `![](path)`, and the vault-wide filename search for `![[name]]`), through
/// `LiveEditor::set_image_resolver`.
pub fn resolve(note_dir: &Path, source: &ImageSource) -> Option<PathBuf> {
    match source {
        ImageSource::Remote(_) => None,
        ImageSource::Path(p) => {
            let p = percent_decode(p.trim_start_matches('<').trim_end_matches('>'));
            Some(note_dir.join(p))
        }
        ImageSource::Embed(name) => Some(note_dir.join(name)),
    }
}

/// Where an image source points (ED-11).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Located {
    /// A file to decode.
    File(PathBuf),
    /// Nothing there (or a note, which v1 doesn't embed): the broken-image
    /// placeholder.
    Missing,
    /// `http(s)://`: never fetched, the remote placeholder.
    Remote,
}

/// What the editor knows without the vault's index (the developer modes, and
/// the app until the index is built): the note's folder only.
pub fn locate(note_dir: &Path, source: &ImageSource) -> Located {
    match resolve(note_dir, source) {
        Some(p) => Located::File(p),
        None => Located::Remote,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_against_the_note_folder() {
        let dir = Path::new("/v/notes");
        let p = |s: &str| resolve(dir, &ImageSource::Path(s.into()));
        assert_eq!(
            p("../att/a%20b.png"),
            Some(PathBuf::from("/v/notes/../att/a b.png"))
        );
        assert_eq!(p("<x y.png>"), Some(PathBuf::from("/v/notes/x y.png")));
        assert_eq!(
            resolve(dir, &ImageSource::Embed("n.png".into())),
            Some(PathBuf::from("/v/notes/n.png"))
        );
        assert_eq!(
            resolve(dir, &ImageSource::Remote("https://e.com/x.png".into())),
            None
        );
    }

    #[test]
    fn paths_are_never_uris() {
        let dir = Path::new("/v/notes");
        for s in [
            "ftp://h/x.png",
            "file:///etc/x.png",
            "data:image/png;base64,AA",
        ] {
            let got = resolve(dir, &ImageSource::Path(s.into())).unwrap();
            assert!(got.starts_with(dir), "{s} -> {got:?}");
        }
        // `//host/x` is the filesystem path `//host/x`, not a network URL.
        assert_eq!(
            resolve(dir, &ImageSource::Path("//h/x.png".into())),
            Some(PathBuf::from("//h/x.png"))
        );
    }
}

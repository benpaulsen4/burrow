//! Image embeds (spec ED-11): where the file is, how big to show it, and
//! decoding it off the main thread.

use burrow_core::markdown::{ImageSource, SizeHint};
use std::path::{Path, PathBuf};

/// Space reserved while an image loads, and the size of a placeholder.
pub const PLACEHOLDER: (i32, i32) = (240, 60);

/// Decode `%XX` escapes (paths in `![](…)` may be URL-encoded). Invalid
/// escapes are kept as written.
pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let Some(h) = s.get(i + 1..i + 3)
            && let Ok(v) = u8::from_str_radix(h, 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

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

/// The size to show an image at (ED-11): its natural size, or the hinted
/// width (and height, or the natural aspect ratio), capped at the column
/// width and never upscaled past its natural size. `natural` is None while
/// it loads: then the hinted size, or the placeholder. (A missing, failed
/// or remote image is always `PLACEHOLDER`; the caller doesn't ask.)
pub fn display_size(
    natural: Option<(i32, i32)>,
    hint: Option<SizeHint>,
    column: i32,
) -> (i32, i32) {
    let column = column.max(1);
    let Some((nw, nh)) = natural.filter(|(w, h)| *w > 0 && *h > 0) else {
        return match hint {
            Some(SizeHint { width, height }) => {
                let w = (width as i32).min(column);
                (w, height.map_or(PLACEHOLDER.1, |h| h as i32))
            }
            None => PLACEHOLDER,
        };
    };
    let (mut w, mut h) = match hint {
        Some(SizeHint {
            width,
            height: Some(height),
        }) => (width as i32, height as i32),
        Some(SizeHint { width, .. }) => {
            let w = width as i32;
            (w, (nh as i64 * w as i64 / nw as i64) as i32)
        }
        None => (nw, nh),
    };
    // Never upscale, and never wider than the column; keep the ratio.
    for cap in [nw, column] {
        if w > cap {
            h = (h as i64 * cap as i64 / w as i64) as i32;
            w = cap;
        }
    }
    (w.max(1), h.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_escapes_and_keeps_bad_ones() {
        assert_eq!(
            percent_decode("Pasted%20image%201.png"),
            "Pasted image 1.png"
        );
        assert_eq!(percent_decode("caf%C3%A9.png"), "café.png");
        assert_eq!(percent_decode("100%.png"), "100%.png");
        assert_eq!(percent_decode("a%zzb"), "a%zzb");
    }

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

    #[test]
    fn natural_size_capped_at_the_column_never_upscaled() {
        assert_eq!(display_size(Some((400, 200)), None, 760), (400, 200));
        assert_eq!(display_size(Some((1520, 400)), None, 760), (760, 200));
        let hint = |w, h| {
            Some(SizeHint {
                width: w,
                height: h,
            })
        };
        assert_eq!(
            display_size(Some((400, 200)), hint(200, None), 760),
            (200, 100)
        );
        assert_eq!(
            display_size(Some((400, 200)), hint(800, None), 760),
            (400, 200)
        );
        assert_eq!(
            display_size(Some((400, 200)), hint(300, Some(50)), 760),
            (300, 50)
        );
    }

    #[test]
    fn reserves_the_hint_or_the_placeholder_until_loaded() {
        assert_eq!(display_size(None, None, 760), PLACEHOLDER);
        let hint = Some(SizeHint {
            width: 380,
            height: None,
        });
        assert_eq!(display_size(None, hint, 760), (380, 60));
        let hint = Some(SizeHint {
            width: 380,
            height: Some(120),
        });
        assert_eq!(display_size(None, hint, 300), (300, 120));
    }
}
